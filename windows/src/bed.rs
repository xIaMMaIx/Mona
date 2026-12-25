//! The bed: two surfaces in the rig's 256-unit space. The sleeping cat is
//! drawn between them, so her chin shows over the low entrance.
use crate::paint::*;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint, Path, Pattern, Pixmap, PixmapPaint, Point,
    SpreadMode, Transform,
};

/// Thread texture, drawn once as a small seamless swatch.
fn fabric() -> Pixmap {
    let mut map = Pixmap::new(129, 87).unwrap();
    let mut g = Pen { map: &mut map, t: Transform::identity(), alpha: 1.0, clip: None };
    let mut seed = 719u32;
    let mut sample = || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 16) as f32 / 65536.0 };
    for ink in [rgba(0.55, 0.25, 0.15, 0.09), rgba(1.0, 1.0, 0.97, 0.16)] {
        for row in 0..24 {
            for col in 0..28 {
                let x = (col as f32 + sample()) * 129.0 / 28.0;
                let y = (row as f32 + sample()) * 87.0 / 24.0;
                g.stroke(&line(x, y, x + sample() * 2.4, y + 1.05), 1.28, ink);
            }
        }
    }
    map
}

fn curve(x: f32, y: f32, segments: &[[f32; 6]], close: bool) -> Option<Path> {
    path(|b| {
        b.move_to(x, y);
        for v in segments { b.cubic_to(v[0], v[1], v[2], v[3], v[4], v[5]) }
        if close { b.close() }
    })
}

/// Clip to a shape within the current clip.
fn inside(g: &mut Pen, shape: &Option<Path>, body: impl FnOnce(&mut Pen)) {
    let Some(p) = shape else { return };
    let saved = g.clip.clone();
    match &mut g.clip {
        Some(mask) => mask.intersect_path(p, FillRule::Winding, true, g.t),
        None => {
            let mut mask = Mask::new(g.map.width(), g.map.height()).unwrap();
            mask.fill_path(p, FillRule::Winding, true, g.t);
            g.clip = Some(mask);
        }
    }
    body(g);
    g.clip = saved;
}

fn all() -> Option<Path> { path(|b| b.push_rect(tiny_skia::Rect::from_xywh(0., 0., 256., 256.).unwrap())) }
fn silk(g: &mut Pen, start: f32, finish: f32, palette: &[u32]) {
    let n = palette.len() as f32 - 1.0;
    let stops = palette.iter().enumerate().map(|(i, &c)| GradientStop::new(i as f32 / n, hex(c, 1.0))).collect();
    let shader = LinearGradient::new(Point::from_xy(0., start), Point::from_xy(0., finish), stops, SpreadMode::Pad, Transform::identity());
    if let Some(shader) = shader { g.shade(&all(), &Paint { shader, anti_alias: true, ..Default::default() }) }
}
fn glow(g: &mut Pen, x: f32, y: f32, rx: f32, ry: f32, c: u32, a: f32) {
    g.glow(x, y, rx, ry, &[(0.0, hex(c, a)), (0.5, hex(c, a * 0.61)), (1.0, hex(c, 0.0))]);
}
fn weave(g: &mut Pen, cloth: &Pixmap) {
    let shader = Pattern::new(cloth.as_ref(), SpreadMode::Repeat, FilterQuality::Nearest, 1.0, Transform::from_scale(1. / 3., 1. / 3.));
    g.shade(&all(), &Paint { shader, ..Default::default() });
}

fn surface(front: bool, cloth: &Pixmap) -> Pixmap {
    let mut map = Pixmap::new(768, 768).unwrap();
    let mut g = Pen { map: &mut map, t: Transform::from_scale(3.0, 3.0), alpha: 1.0, clip: None };
    let g = &mut g;
    let back = [[8., 136., 59., 120., 125., 120.], [202., 120., 248., 139., 248., 172.]];
    let bottom = [[248., 213., 193., 232., 128., 232.], [61., 232., 8., 213., 8., 172.]];
    let rim = [
        [8., 158., 18., 151., 30., 153.], [47., 156., 45., 182., 67., 196.], [91., 212., 147., 214., 181., 200.],
        [210., 188., 205., 158., 227., 153.], [240., 150., 248., 160., 248., 172.],
    ];
    let edge = curve(8., 172., &rim, false);
    let shell = curve(8., 172., &[if front { &rim[..] } else { &back[..] }, &bottom[..]].concat(), true);
    if !front {
        glow(g, 128., 221., 128., 24., 0x431E1A, 0.25);
        glow(g, 128., 222., 100., 15., 0x48253A, 0.23);
        g.stroke(&shell, 6., hex(0xFFFAEF, 1.));
        inside(g, &shell, |g| {
            silk(g, 119., 181., &[0xFFE4B9, 0xFFC68F, 0xE39460, 0xAE593D]);
            glow(g, 84., 124., 109., 20., 0xFFF2D2, 0.77);
            let seam = curve(16., 161., &[[32., 115., 227., 112., 240., 162.]], false);
            g.stroke(&seam, 1.65, hex(0xBA6739, 0.37));
            g.dashed(&seam, 1.25, hex(0xFFF0CF, 1.), &[3., 3.5]);
            for x in [42f32, 76., 117., 159., 197., 219.] {
                let h = ((x - 128.) / 99.).powi(2);
                let fold = curve(x, 120. + h * 21., &[[x, 125. + h * 24., x + (128. - x) * 0.12, 144. + h * 14., x + (128. - x) * 0.21, 148. + h * 16.]], false);
                g.stroke(&fold, 4., hex(0xCC6E49, 0.09));
                g.stroke(&fold, 1., hex(0xC77746, 0.20));
            }
            inside(g, &oval(128., 178., 200., 78.), |g| {
                silk(g, 139., 173., &[0xD68053, 0xB56242, 0xA5553E]);
                glow(g, 103., 142., 94., 18., 0xFFE3AE, 0.42);
                inside(g, &oval(126., 188., 180., 61.), |g| {
                    silk(g, 157., 212., &[0xD59060, 0xF9CB93, 0xFFEABF, 0xF8BA80]);
                    glow(g, 102., 187., 80., 27., 0xFFF8D4, 0.82);
                    glow(g, 139., 203., 78., 21., 0x98533E, 0.41);
                });
            });
            weave(g, cloth);
        });
        return map;
    }
    inside(g, &shell, |g| {
        silk(g, 153., 232., &[0xFFCC9C, 0xF3A874, 0xF5A672, 0xE28957, 0xAE5236]);
        glow(g, 116., 214., 115., 20., 0xFFD197, 0.88);
        glow(g, 22., 174., 23., 27., 0xFFE3AD, 0.87);
        glow(g, 224., 165., 22., 28., 0xFFEAC0, 0.76);
        glow(g, 231., 214., 73., 27., 0x97402C, 0.47);
        for (x, u) in [(53., -1.), (201., 1.)] {
            let fold = curve(x, 181., &[[x + 3. * u, 192., x + 8. * u, 201., x + 15. * u, 208.]], false);
            g.stroke(&fold, 6., hex(0xA84731, 0.09));
            g.stroke(&fold, 1.5, hex(0xA84731, 0.18));
        }
        // Rounded piping rolls over the soft front bolster.
        for i in 0..12 {
            let width = 26. - 2. * i as f32;
            g.stroke(&edge, width, hex(0xFFE9BD, (1. - width / 28.) * 0.38));
        }
        g.stroke(&edge, 2.5, hex(0xFFF2CA, 0.83));
        g.stroke(&curve(248., 172., &bottom, false), 7., hex(0x843925, 0.28));
        let hem = curve(15., 178., &[[23., 212., 74., 223., 128., 223.], [182., 223., 231., 212., 241., 178.]], false);
        g.stroke(&hem, 2., hex(0xAA4F34, 0.41));
        g.dashed(&hem, 1.45, hex(0xFFE8C5, 1.), &[3.5, 3.5]);
        weave(g, cloth);
    });
    // A small sewn-on paw patch, just to the right of the entrance.
    g.at(165., 213., -0.17, 1., 1., |g| {
        let patch = pill(-15., -10., 30., 20., 7.);
        g.stroke(&patch, 3.2, hex(0x954529, 0.28));
        g.fill(&patch, hex(0xFFF2D8, 1.));
        g.dashed(&patch, 0.75, hex(0xD48B59, 1.), &[1.4, 2.1]);
        let copper = hex(0xB7603B, 1.);
        g.fill(&curve(-5., 4., &[[-6., 2., -3., -2., 0., -2.], [3., -2., 6., 2., 5., 4.], [4., 6., 1., 4., 0., 4.], [-1., 4., -4., 6., -5., 4.]], true), copper);
        for s in [-1., 1.] {
            g.fill(&oval(s * 2.2, -4.4, 3.2, 4.1), copper);
            g.fill(&oval(s * 6.1, -1.8, 3.1, 3.8), copper);
        }
    });
    map
}

/// A rounded rectangle.
pub fn pill(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let (r, k) = (r.min(w / 2.).min(h / 2.), 0.4477);
    let (x1, y1, c) = (x + w, y + h, r * k);
    path(|b| {
        b.move_to(x + r, y);
        b.line_to(x1 - r, y);
        b.cubic_to(x1 - c, y, x1, y + c, x1, y + r);
        b.line_to(x1, y1 - r);
        b.cubic_to(x1, y1 - c, x1 - c, y1, x1 - r, y1);
        b.line_to(x + r, y1);
        b.cubic_to(x + c, y1, x, y1 - c, x, y1 - r);
        b.line_to(x, y + r);
        b.cubic_to(x, y + c, x + c, y, x + r, y);
        b.close();
    })
}

/// Average the source pixels under each destination pixel.
fn shrink(src: &Pixmap, side: u32) -> Pixmap {
    let (n, k) = (src.width() as usize, src.width() as f32 / side as f32);
    let mut out = Pixmap::new(side, side).unwrap();
    let span = |i: usize| ((i as f32 * k) as usize, (((i + 1) as f32 * k).ceil() as usize).min(n));
    for y in 0..side as usize {
        for x in 0..side as usize {
            let ((x0, x1), (y0, y1)) = (span(x), span(y));
            let mut sum = [0u32; 4];
            for v in y0..y1 { for u in x0..x1 { for c in 0..4 { sum[c] += src.data()[(v * n + u) * 4 + c] as u32 } } }
            let count = ((x1 - x0) * (y1 - y0)).max(1) as u32;
            for c in 0..4 { out.data_mut()[(y * side as usize + x) * 4 + c] = ((sum[c] + count / 2) / count) as u8 }
        }
    }
    out
}

pub struct Bed { full: [Pixmap; 2], scaled: [Pixmap; 2] }
impl Bed {
    pub fn new(side: u32) -> Self {
        let cloth = fabric();
        let full = [surface(false, &cloth), surface(true, &cloth)];
        let scaled = [shrink(&full[0], side), shrink(&full[1], side)];
        Bed { full, scaled }
    }
    pub fn resize(&mut self, side: u32) {
        if self.scaled[0].width() != side { self.scaled = [shrink(&self.full[0], side), shrink(&self.full[1], side)] }
    }
    pub fn draw(&self, map: &mut Pixmap, front: bool, x: i32, y: i32) {
        map.draw_pixmap(x, y, self.scaled[front as usize].as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
}

pub fn energy_color(stamina: f64) -> Color { hex(if stamina < 0.20 { 0xFF9500 } else { 0xFFCC00 }, 1.0) }
