//! Everything drawn around the rendered cat: shadows, hearts, stars, bubbles.
//! Drawn on the CPU in the rig's 256-unit space, with Y down.
use crate::geom::*;
use crate::gpu::{Frame, Gpu};
use crate::pose::*;
use std::f32::consts::{PI, TAU};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, RadialGradient, Shader,
    SpreadMode, Stroke, StrokeDash, Transform,
};

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::from_rgba(unit(r as f64) as f32, unit(g as f64) as f32, unit(b as f64) as f32, unit(a as f64) as f32).unwrap()
}
pub fn hex(rgb: u32, a: f32) -> Color {
    let c = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.0;
    rgba(c(16), c(8), c(0), a)
}
fn gold() -> Color { rgba(1.0, 0.74, 0.09, 1.0) }
fn milk() -> Color { Color::WHITE }
fn charcoal() -> Color { rgba(0.20, 0.15, 0.14, 1.0) }

/// A transform and an opacity over a pixmap.
pub struct Pen<'a> { pub map: &'a mut Pixmap, pub t: Transform, pub alpha: f32, pub clip: Option<tiny_skia::Mask> }

pub fn path(f: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut b = PathBuilder::new();
    f(&mut b);
    b.finish()
}
pub fn oval(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    tiny_skia::Rect::from_xywh(x - w / 2.0, y - h / 2.0, w.max(0.001), h.max(0.001)).and_then(PathBuilder::from_oval)
}
pub fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Path> { path(|b| { b.move_to(x0, y0); b.line_to(x1, y1) }) }

impl Pen<'_> {
    fn paint(&self, c: Color) -> Paint<'static> {
        let mut c = c;
        c.apply_opacity(self.alpha.clamp(0.0, 1.0));
        Paint { shader: Shader::SolidColor(c), anti_alias: true, ..Default::default() }
    }
    pub fn fill(&mut self, p: &Option<Path>, c: Color) {
        let paint = self.paint(c);
        self.shade(p, &paint);
    }
    pub fn shade(&mut self, p: &Option<Path>, paint: &Paint) {
        if let Some(p) = p { self.map.fill_path(p, paint, FillRule::Winding, self.t, self.clip.as_ref()) }
    }
    pub fn dashed(&mut self, p: &Option<Path>, width: f32, c: Color, dash: &[f32]) {
        let paint = self.paint(c);
        let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, dash: StrokeDash::new(dash.to_vec(), 0.0), ..Default::default() };
        if let Some(p) = p { self.map.stroke_path(p, &paint, &s, self.t, self.clip.as_ref()) }
    }
    pub fn stroke(&mut self, p: &Option<Path>, width: f32, c: Color) { self.dashed(p, width, c, &[]) }
    fn both(&mut self, p: &Option<Path>, fill: Color, width: f32, edge: Color) {
        self.fill(p, fill);
        self.stroke(p, width, edge);
    }
    pub fn at(&mut self, x: f32, y: f32, angle: f32, sx: f32, sy: f32, body: impl FnOnce(&mut Pen)) {
        if sx.abs() <= 0.001 || sy.abs() <= 0.001 { return }
        let saved = (self.t, self.alpha);
        self.t = self.t.pre_translate(x, y).pre_rotate(angle.to_degrees()).pre_scale(sx, sy);
        body(self);
        (self.t, self.alpha) = saved;
    }
    /// A radial gradient squeezed into an ellipse.
    pub fn glow(&mut self, x: f32, y: f32, rx: f32, ry: f32, stops: &[(f32, Color)]) {
        self.at(x, y, 0.0, rx, ry, |g| {
            let stops = stops.iter().map(|&(at, mut c)| { c.apply_opacity(g.alpha); GradientStop::new(at, c) }).collect();
            let o = tiny_skia::Point::zero();
            if let Some(shader) = RadialGradient::new(o, o, 1.0, stops, SpreadMode::Pad, Transform::identity()) {
                g.shade(&oval(0.0, 0.0, 2.0, 2.0), &Paint { shader, anti_alias: true, ..Default::default() });
            }
        });
    }
    fn shadow(&mut self, x: f32, y: f32, rx: f32, ry: f32, opacity: f32) {
        if opacity <= 0.001 { return }
        let v = 0.14;
        self.glow(x, y, rx, ry, &[(0.0, rgba(v, v, v, opacity)), (0.5, rgba(v, v, v, opacity * 0.5)), (1.0, rgba(v, v, v, 0.0))]);
    }
    /// A few heavy rounded letters, centred on the origin. The accents need
    /// so few that no font has to be loaded.
    fn label(&mut self, text: &str, size: f32, c: Color) {
        let cap = size * 0.70;
        let weight = size * 0.17;
        let widths: Vec<f32> = text.chars().map(|c| match c { 'M' => 0.78, 'W' => 0.98, 'O' => 0.76, '!' => 0.02, '?' => 0.50, _ => 0.52 } * cap).collect();
        let gap = weight + size * 0.09;
        let mut x = -(widths.iter().sum::<f32>() + gap * (widths.len() as f32 - 1.0)) / 2.0;
        for (letter, w) in text.chars().zip(widths) {
            let h = cap - weight;
            self.at(x, -h / 2.0, 0.0, 1.0, 1.0, |g| {
                let poly = |points: &[(f32, f32)]| path(|b| {
                    for (i, p) in points.iter().enumerate() {
                        if i == 0 { b.move_to(p.0 * w, p.1 * h) } else { b.line_to(p.0 * w, p.1 * h) }
                    }
                });
                let dot = |g: &mut Pen, x: f32| g.fill(&oval(x, h, weight * 1.25, weight * 1.25), c);
                match letter {
                    'M' => g.stroke(&poly(&[(0., 1.), (0., 0.), (0.5, 0.68), (1., 0.), (1., 1.)]), weight, c),
                    'W' => g.stroke(&poly(&[(0., 0.), (0.25, 1.), (0.5, 0.18), (0.75, 1.), (1., 0.)]), weight, c),
                    'Z' => g.stroke(&poly(&[(0., 0.), (1., 0.), (0., 1.), (1., 1.)]), weight, c),
                    'E' => {
                        g.stroke(&poly(&[(1., 0.), (0., 0.), (0., 1.), (1., 1.)]), weight, c);
                        g.stroke(&poly(&[(0., 0.5), (0.85, 0.5)]), weight, c);
                    }
                    'O' => g.stroke(&oval(w / 2.0, h / 2.0, w, h), weight, c),
                    '!' => { g.stroke(&line(0., 0., 0., h * 0.58), weight * 1.12, c); dot(g, 0.0) }
                    '?' => {
                        g.stroke(&path(|b| {
                            b.move_to(0., h * 0.26);
                            b.cubic_to(0.02 * w, -0.10 * h, w, -0.10 * h, w, 0.27 * h);
                            b.cubic_to(w, 0.47 * h, 0.5 * w, 0.44 * h, 0.5 * w, 0.66 * h);
                        }), weight, c);
                        dot(g, 0.5 * w);
                    }
                    '+' | '-' => {
                        g.stroke(&poly(&[(0., 0.5), (1., 0.5)]), weight, c);
                        if letter == '+' { g.stroke(&line(w / 2., (h - w) / 2., w / 2., (h + w) / 2.), weight, c) }
                    }
                    'x' => { g.stroke(&poly(&[(0., 0.1), (1., 0.9)]), weight, c); g.stroke(&poly(&[(1., 0.1), (0., 0.9)]), weight, c) }
                    _ => {}
                }
            });
            x += w + gap;
        }
    }
}

/// Alternating long and short points around a circle.
fn star(points: usize, long: f32, short: f32) -> Option<Path> {
    path(|b| {
        for j in 0..points {
            let a = j as f32 * TAU / points as f32;
            let r = if j % 2 == 0 { long } else { short };
            if j == 0 { b.move_to(r * a.sin(), -r * a.cos()) } else { b.line_to(r * a.sin(), -r * a.cos()) }
        }
        b.close();
    })
}
fn heart(tip: f32, wide: f32, narrow: f32, top: f32) -> Option<Path> {
    path(|b| {
        b.move_to(0., tip);
        b.cubic_to(-wide, -5., -narrow, -top, 0., 0.);
        b.cubic_to(narrow, -top, wide, -5., 0., tip);
        b.close();
    })
}

/// Halve twice-size pixels with a box filter.
pub fn halve(src: &[u8], side: usize) -> Vec<u8> {
    let n = side / 2;
    let mut out = vec![0u8; n * n * 4];
    for y in 0..n {
        let (a, b) = (&src[2 * y * side * 4..], &src[(2 * y + 1) * side * 4..]);
        for x in 0..n * 4 {
            let i = x / 4 * 8 + x % 4;
            out[y * n * 4 + x] = ((a[i] as u32 + a[i + 4] as u32 + b[i] as u32 + b[i + 4] as u32 + 2) / 4) as u8;
        }
    }
    out
}

fn blur(alpha: &mut [f32], w: usize, h: usize, radius: usize) {
    let mut line = vec![0f32; w.max(h)];
    let k = 1.0 / (2 * radius + 1) as f32;
    let mut pass = |start: usize, step: usize, n: usize| {
        for i in 0..n { line[i] = alpha[start + i * step] }
        let get = |i: isize| if i < 0 || i >= n as isize { 0.0 } else { line[i as usize] };
        let r = radius as isize;
        let mut sum: f32 = (-r..=r).map(get).sum();
        for i in 0..n {
            alpha[start + i * step] = sum * k;
            sum += get(i as isize + r + 1) - get(i as isize - r);
        }
    };
    for y in 0..h { pass(y * w, 1, w) }
    for x in 0..w { pass(x, w, h) }
}

/// Source-over of the cat at (ox, oy), with its soft drop shadow beneath.
fn sprite(map: &mut Pixmap, cat: &[u8], n: usize, ox: i32, oy: i32, scale: f32) {
    let (w, h) = (map.width() as usize, map.height() as usize);
    let mut mask = vec![0f32; w * h];
    let place = |x: usize, y: usize| {
        let (px, py) = (x as i32 + ox, y as i32 + oy);
        (px >= 0 && py >= 0 && px < w as i32 && py < h as i32).then_some(py as usize * w + px as usize)
    };
    for y in 0..n { for x in 0..n { if let Some(i) = place(x, y) { mask[i] = cat[(y * n + x) * 4 + 3] as f32 / 255.0 } } }
    let radius = (1.1 * scale).round().max(1.0) as usize;
    blur(&mut mask, w, h, radius);
    blur(&mut mask, w, h, radius);
    let down = scale.round().max(1.0) as usize;
    let data = map.data_mut();
    for i in down * w..w * h {
        let a = mask[i - down * w] * 0.18;
        if a <= 0.002 { continue }
        let p = &mut data[i * 4..i * 4 + 4];
        for (k, v) in p.iter_mut().enumerate() { *v = (if k == 3 { 255.0 } else { 15.3 } * a + *v as f32 * (1.0 - a)).round() as u8 }
    }
    for y in 0..n {
        for x in 0..n {
            let s = &cat[(y * n + x) * 4..][..4];
            if s[3] == 0 { continue }
            let Some(i) = place(x, y) else { continue };
            for k in 0..4 {
                let d = &mut data[i * 4 + k];
                *d = (s[k] as u32 + (*d as u32 * (255 - s[3] as u32) + 127) / 255).min(255) as u8;
            }
        }
    }
}

pub struct Placement {
    /// Side of the cat in pixels, and her top left corner within the canvas.
    pub side: u32,
    pub x: i32,
    pub y: i32,
    /// Pixels per point.
    pub scale: f32,
}

/// Render one complete frame. Returns the joints for touch and shadows.
pub fn draw(gpu: &mut Gpu, map: &mut Pixmap, m: &Moment, at: &Placement) -> windows::core::Result<[V4; 30]> {
    let Frame { rgba: big, side, joints } = gpu.render(m, at.side * 2, 2)?;
    let cat = halve(&big, side);
    let t = m.pose.progress(m.time) as f32;
    let cycle = t * TAU;
    let p: Vec<(f32, f32)> = joints.iter().map(|j| (j[0], j[1])).collect();
    let head = p[0];
    let k = at.side as f32 / 256.0;
    let base = Transform::from_row(k, 0.0, 0.0, k, at.x as f32, at.y as f32);
    let mut g = Pen { map, t: base, alpha: 1.0, clip: None };

    // The edge trajectory lifts the whole sprite. Put its shadow back on the
    // ground and diffuse it as the gap widens.
    let gap = if m.edge_leap >= 0.0 { m.edge_height.max(0.0) as f32 * 256.0 } else { 0.0 };
    let air = (gap / 64.0).min(1.0);
    g.shadow(128.0, 198.0 + gap, 83.0 + 10.0 * air, 22.0 + 8.0 * air, 0.21 - 0.103 * air);
    for i in [1, 2, 13, 17, 21, 25] {
        let height = joints[i][2].max(0.0);
        let limb = i > 2;
        let (rx, ry, dark, fade) = if limb { (18.0, 5.5, 0.26, 0.71) } else { (44.0, 12.0, 0.13, 0.10) };
        g.shadow(p[i].0, p[i].1 + height * 61.49 + gap, rx, ry, dark - (height + gap / 61.49) * fade);
    }
    if m.pose == Pose::Roll {
        let s = (t * PI).sin();
        g.at(128.0, 198.0, 0.0, s, s, |g| g.fill(&oval(0.0, 0.0, 115.0, 14.0), gold()));
    }
    if matches!(m.pose, Pose::Brake | Pose::Sprint) {
        let sign = if m.yaw < 0.0 { 1.0 } else { -1.0 };
        for i in 0..3 {
            let k = (t + i as f32 / 3.0) % 1.0;
            let x = 128.0 + sign * (66.0 + 48.0 * k);
            g.alpha = (k * PI).sin() * (m.yaw.sin().abs() as f32);
            if m.pose == Pose::Sprint {
                let y = 120.0 + 13.0 * i as f32;
                g.stroke(&line(x, y, x - sign * 24.0, y + 2.0), 4.0, milk());
            } else { g.fill(&oval(x, 184.0 - 23.0 * k, 14.0 - 9.0 * k, 14.0 - 9.0 * k), milk()) }
        }
        g.alpha = 1.0;
    }
    sprite(g.map, &cat, side / 2, at.x, at.y, at.scale);

    if m.pose == Pose::Groom && m.trick == Trick::None { groom_accent(&mut g, m.time as f32, head, p[2], m.yaw as f32) }
    if m.trick != Trick::None { trick(&mut g, m, &p) }
    if m.hunt == Hunt::Spotted {
        let k = (m.hunt_time as f32 * PI).sin();
        for s in [-1.0, 1.0] {
            g.at(head.0 + s * 51.0, (head.1 - 48.0 - 12.0 * k).max(18.0), s * 0.2, k, k, |g| g.both(&star(8, 17.0, 6.0), gold(), 3.0, milk()));
        }
    }
    let side = if head.0 > 128.0 { -1.0 } else { 1.0 };
    if m.emphasis > 0.01 {
        let a = m.emphasis as f32;
        let s = 0.6 + 0.49 * a;
        g.at((head.0 + side * 55.0).clamp(28.0, 228.0), (head.1 - 61.0 - 6.0 * a).max(26.0), side * 0.12, s, s, |g| {
            g.alpha = a;
            let mut badge = |c, text| { g.both(&oval(0., 0., 31., 31.), c, 3.5, milk()); g.label(text, 23.0, charcoal()) };
            match m.interest {
                Interest::Close => badge(rgba(1.0, 0.33, 0.30, 1.0), "x"),
                Interest::Zoom => badge(rgba(0.18, 0.77, 0.31, 1.0), "+"),
                Interest::Minimize => badge(gold(), "-"),
                Interest::Forbidden => { g.fill(&oval(0., 0., 36., 36.), milk()); g.label("!", 31.0, charcoal()) }
                _ => {}
            }
        });
    }
    let doubt = if m.interest == Interest::Help { m.emphasis } else { m.confusion } as f32;
    if doubt > 0.03 && m.pose != Pose::Dizzy {
        let s = 0.75 + doubt * 0.39;
        g.at(head.0 + side * 46.0, (head.1 - 57.0 - 6.0 * doubt).max(24.0), side * 0.19, s, s, |g| {
            g.alpha = (2.5 * doubt).min(1.0);
            g.fill(&oval(0., 0., 38., 42.), milk());
            g.label("?", 37.0, charcoal());
        });
    }
    match m.pose {
        Pose::Dizzy => {
            let appear = ((t - 0.338) / 0.11).min((0.927 - t) / 0.12).clamp(0.0, 1.0);
            for j in 0..4 {
                let a = cycle * 2.83 * m.spin_sign as f32 + j as f32 * PI / 2.0;
                let s = appear * (1.0 + 0.18 * a.sin());
                g.at(head.0 + a.cos() * 51.0, (head.1 - 62.0).max(31.0) + a.sin() * 12.0, a * 0.67, s, s,
                     |g| g.both(&star(10, 12.0, 5.8), gold(), 2.7, milk()));
            }
        }
        Pose::Left | Pose::Right | Pose::Both => {
            let k = if m.pounce >= 0.0 { (m.pounce - 0.71) / 0.24 } else { (t - 0.351) / 0.293 };
            let paws: &[usize] = match m.pose { Pose::Both => &[13, 17], Pose::Left => &[13], _ => &[17] };
            for &i in paws.iter().filter(|_| k > 0.0 && k < 1.0) {
                for a in [-1.2, -0.53, 0.27, 1.13] {
                    g.at(p[i].0, p[i].1, a + if i == 13 { 0.24 } else { -0.24 }, 1.0, 1.0, |g| {
                        let start = 11.0 + k * 13.0;
                        let ray = line(0.0, start, 0.0, start + 13.0 * (k * PI).sin());
                        g.stroke(&ray, 6.4, milk());
                        g.stroke(&ray, 3.5, charcoal());
                    });
                }
            }
        }
        Pose::Loading => g.at(p[27].0, p[27].1, cycle * 3.0, 1.0, 1.0, |g| {
            for i in 0..10 {
                let a = i as f32 * PI / 5.0;
                g.fill(&oval(10.5 * a.cos(), 10.5 * a.sin(), 4.8, 4.8), rgba(0.15, 0.15, 0.15, 0.15 + 0.089 * i as f32));
            }
        }),
        Pose::Meow => {
            let s = (t * 7.0).min((0.94 - t) * 7.0).clamp(0.0, 1.0) * (1.0 + 0.047 * (cycle * 2.0).sin());
            g.at(128.0 + side * 52.0, 31.0 + 4.0 * cycle.cos(), side * 0.091, s, s, |g| {
                for o in [oval(0., 0., 119., 49.), oval(-side * 19., 29., 10., 8.), oval(-side * 26., 40., 5.8, 5.3)] {
                    g.both(&o, milk(), 2.5, charcoal());
                }
                g.label("MEOW!", 27.0, charcoal());
            });
        }
        Pose::Sleep | Pose::Lie => {
            let amount = if m.pose == Pose::Lie { (t - 0.82) / 0.18 } else { 1.0 - 1.8 * m.scroll[0].hypot(m.scroll[1]) }.max(0.0);
            for j in 0..3 {
                let k = (t + j as f32 / 3.0) % 1.0;
                let s = amount * (0.52 + 0.77 * k);
                g.at(head.0 + 12.0 + 25.0 * k + 6.0 * (k * 6.28).sin(), head.1 - 49.0 - 77.0 * k, 0.12 * (k * 6.28).sin(), s, s, |g| {
                    g.alpha = (4.0 * k).min(4.0 * (1.0 - k)).min(1.0);
                    g.label("Z", 25.0, charcoal());
                });
            }
        }
        Pose::Purr => {
            let amount = (t * 8.0).min((1.0 - t) * 8.0).clamp(0.0, 1.0);
            for s in [-1.0, 1.0] {
                for i in 0..2 {
                    let x = head.0 + s * (49.0 + i as f32 * 8.0 + 2.0 * (cycle * 12.0).sin());
                    g.at(x, head.1, 0.0, amount, amount, |g| {
                        g.stroke(&path(|b| { b.move_to(0., -9.); b.quad_to(s * 5., 0., 0., 9.) }), 3.4, rgba(0.24, 0.24, 0.24, 0.68));
                    });
                }
                let k = (t * 2.0 + if s > 0.0 { 0.46 } else { 0.0 }) % 1.0;
                let z = amount * (k * PI).sin();
                g.at(head.0 + s * (35.0 + 15.0 * k), (head.1 - 41.0 - 41.0 * k).max(16.0), s * 0.28, z, z,
                     |g| g.both(&heart(10., 26., 8., 17.), gold(), 2.1, milk()));
            }
        }
        Pose::Yarn => {
            let (x, y) = (if m.facing_left { 45.0 } else { 211.0 }, 194.0 + 4.0 * cycle.sin());
            g.stroke(&path(|b| { b.move_to(p[17].0, p[17].1); b.quad_to(128., 221., x, y) }), 2.8, gold());
            yarn(&mut g, x, y, cycle);
        }
        _ => {}
    }
    Ok(joints)
}

fn trick(g: &mut Pen, m: &Moment, p: &[(f32, f32)]) {
    let (u, head) = (m.trick_phase as f32, p[0]);
    let amount = (6.0 * u).min(6.0 * (1.0 - u)).clamp(0.0, 1.0);
    let glint = |g: &mut Pen, x: f32, y: f32, a: f32, r: f32| {
        g.at(x.clamp(22., 234.), y.clamp(22., 231.), a, r, r, |g| g.both(&star(8, 14.0, 5.1), gold(), 2.8, milk()))
    };
    match m.trick {
        Trick::Knead | Trick::Hug => for s in [-1.0, 1.0] {
            let k = (u * 1.8 + if s > 0.0 { 0.5 } else { 0.0 }) % 1.0;
            let z = amount * (PI * k).sin() * if m.trick == Trick::Hug { 1.18 } else { 0.9 };
            g.at((head.0 + s * (52.0 + 19.0 * k)).clamp(24., 232.), (head.1 - 6.0 - 60.0 * k).max(19.0), s * 0.28, z, z,
                 |g| g.both(&heart(12., 28., 8., 19.), rgba(1.0, 0.38, 0.46, 1.0), 2.9, milk()));
        },
        Trick::CatchAir | Trick::Peek => {
            let k = (u - if m.trick == Trick::Peek { 0.53 } else { 0.31 }) / 0.42;
            if k > 0.0 && k < 1.0 { glint(g, head.0 + 58.0 * m.trick_side as f32, head.1 - 8.0 - 41.0 * k, k * 1.2, 1.09 * (k * PI).sin()) }
        }
        Trick::Dance | Trick::Flop => for s in [-1.0, 1.0] {
            let a = u * 5.0 * PI + s * 1.57;
            glint(g, 128.0 + s * (85.0 + 6.0 * a.sin()), 92.0 + 29.0 * a.cos(), s * u * 3.0, amount * (0.76 + 0.29 * a.cos()));
        },
        Trick::Bounce => for (j, s) in [(13, -1.0), (17, 1.0)] {
            let k = (u - 0.69) / 0.29;
            if k > 0.0 && k < 1.0 { glint(g, p[j].0 + s * (21.0 + 17.0 * k), p[j].1 - 8.0 * k, 0.06, 0.67 * (k * PI).sin()) }
        },
        Trick::None => {}
    }
}

/// A short trail curves down outside each ear as the paw sweeps the cheek.
fn groom_accent(g: &mut Pen, time: f32, head: (f32, f32), hip: (f32, f32), yaw: f32) {
    let (finish, right) = (time > 8.0, time < 4.0);
    let k = (time - if finish { 8.29 } else if right { 3.0 } else { 5.16 }) / if finish { 0.48 } else { 0.42 };
    let visible = ((yaw.cos() - 0.42) * 3.0).clamp(0.0, 1.0);
    if !(k > 0.0 && k < 1.0) || visible <= 0.0 { return }
    let ink = rgba(0.99, 0.68, 0.075, 1.0);
    let alpha = visible * (5.0 * k).min(4.0 * (1.0 - k)).min(1.0);
    if finish {
        let s = 14.0 * (PI * k).sin();
        g.at(hip.0 - 30.0, hip.1 - 32.0 - 20.0 * k, 0.55 * k - 0.1, s, s, |g| {
            g.alpha = alpha;
            let sparkle = path(|b| {
                b.move_to(0., -1.);
                b.quad_to(0.14, -0.14, 1., 0.);
                b.quad_to(0.14, 0.14, 0., 1.);
                b.quad_to(-0.14, 0.14, -1., 0.);
                b.quad_to(-0.14, -0.14, 0., -1.);
                b.close();
            });
            g.both(&sparkle, ink, 0.21, milk());
        });
    } else {
        g.at(head.0, head.1, 0.0, if right { -1.0 } else { 1.0 }, 1.0, |g| {
            g.alpha = alpha;
            for i in 0..2 {
                let i = i as f32;
                let (x, mid, half) = (66.0 - 15.0 * k + 12.0 * i, -32.0 + 43.0 * k - 7.0 * i, (18.0 - 6.0 * i) * (PI * k).sin());
                g.both(&path(|b| {
                    b.move_to(x, mid - half);
                    b.quad_to(x + 11., mid, x - 4., mid + half);
                    b.quad_to(x - 1., mid, x, mid - half);
                    b.close();
                }), ink, 3.0, milk());
            }
        });
    }
}

fn yarn(g: &mut Pen, x: f32, y: f32, angle: f32) {
    g.at(x, y, angle, 1.0, 1.0, |g| {
        g.both(&oval(0., 0., 50., 50.), rgba(1.0, 0.76, 0.19, 1.0), 3.0, milk());
        let thread = rgba(0.84, 0.53, 0.08, 0.74);
        // Each strand ends on the ball's outline, so no clip is needed.
        for i in [-15.0f32, -8.0, -1.0, 6.0, 13.0] {
            let h = (22.0f32 * 22.0 - i * i).sqrt();
            g.stroke(&path(|b| { b.move_to(i, -h); b.quad_to(i - 9.0, 0.0, i, h) }), 2.1, thread);
        }
        for i in [-9.0f32, 0.0, 9.0] {
            let w = (22.0f32 * 22.0 - i * i).sqrt();
            g.stroke(&path(|b| { b.move_to(-w, i); b.quad_to(0.0, i + 9.0, w, i) }), 2.1, thread);
        }
    });
}

/// Erase a soft disc around the pointer, so that she never hides the target.
/// `cursor` and `side` are in points, with `scale` pixels per point.
pub fn protect(map: &mut Pixmap, cursor: Point, side: f64, scale: f64, petting: f64) {
    let depth = unit(petting);
    let inner = 20.0 - 16.0 * depth;
    let outer = inner + bound(side * 0.13, 6.0, 16.0) * (1.0 - 0.48 * depth);
    let (w, h) = (map.width() as usize, map.height() as usize);
    let range = |c: f64, n: usize| (((c - outer) * scale).floor().max(0.0) as usize).min(n)..(((c + outer) * scale).ceil().max(0.0) as usize).min(n);
    let data = map.data_mut();
    for y in range(cursor.y, h) {
        for x in range(cursor.x, w) {
            let d = ((x as f64 + 0.5) / scale - cursor.x).hypot((y as f64 + 0.5) / scale - cursor.y);
            let keep = smooth((d - inner) / (outer - inner));
            if keep >= 1.0 { continue }
            for v in &mut data[(y * w + x) * 4..][..4] { *v = (*v as f64 * keep).round() as u8 }
        }
    }
}
