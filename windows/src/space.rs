//! A home beside the pointer. Only the goal is chosen here; `motion` still
//! owns the cat's position, acceleration and arrival.
use crate::geom::*;

const HOME: f64 = -0.68;

#[derive(Clone, Debug)]
pub struct CompanionSpace {
    frame: Option<Rect>,
    heading: f64,
    anchor: Option<Point>,
    control: Option<Rect>,
    last: Option<(Point, f64, Point)>,
    corner: Option<f64>,
}
impl Default for CompanionSpace {
    fn default() -> Self { CompanionSpace { frame: None, heading: HOME, anchor: None, control: None, last: None, corner: None } }
}

/// Follows the intersections of the comfort circle and the usable area.
struct Search { mouse: Point, desired: Point, radius: f64, ux: f64, uy: f64, best: Point, cost: f64 }
impl Search {
    fn consider(&mut self, area: Rect, x: f64, y: f64) {
        let p = area.clamp(pt(x, y));
        let v = p - self.mouse;
        let d = v.len();
        let alignment = (v.x * self.ux + v.y * self.uy) / d.max(0.0001);
        let value = 1.0 - alignment + if d < self.radius { 12.0 } else { 3.0 } * (d - self.radius).abs() / self.radius;
        if value < self.cost { self.best = p; self.cost = value }
    }
    fn area(&mut self, l: f64, r: f64, b: f64, t: f64) {
        if l > r || b > t { return }
        let a = rect(l, b, r - l, t - b);
        self.consider(a, self.desired.x, self.desired.y);
        if self.cost < 1e-7 { return }
        let m = self.mouse;
        let reach = |d: f64| (self.radius * self.radius - d * d).max(0.0).sqrt();
        let (xs, ys) = ([l, r].map(|x| (x, reach(x - m.x))), [b, t].map(|y| (y, reach(y - m.y))));
        for (x, y) in xs { self.consider(a, x, m.y + y); self.consider(a, x, m.y - y) }
        for (y, x) in ys { self.consider(a, m.x + x, y); self.consider(a, m.x - x, y) }
    }
}

impl CompanionSpace {
    /// Keep the side of the approach after a jump. A stationary cursor should
    /// not make the cat walk across it to regain her usual side.
    pub fn approach(&mut self, body: Point, point: Point) {
        self.heading = (body.y - point.y).atan2(body.x - point.x);
        self.anchor = Some(point);
        self.last = None;
    }

    pub fn destination(&mut self, mouse: Point, display: Rect, size: f64, avoid: Option<Rect>) -> Point {
        let half = size / 2.0;
        let room = display.room(size);
        // The cursor has a physical footprint even on the smallest pet.
        let radius = (0.76 * size).max(21.0 + 0.33 * size);
        if self.frame != Some(display) { *self = CompanionSpace { frame: Some(display), ..Default::default() } }
        // Two edges can pinch a whole quadrant off the circle in a corner.
        // Turn inward ahead of it while both routes are open.
        let horizontal = (mouse.x - room.x).min(room.max_x() - mouse.x);
        let vertical = (mouse.y - room.y).min(room.max_y() - mouse.y);
        let near = horizontal.max(vertical);
        let zone = (2.6 * radius).min(0.49 * room.w.min(room.h));
        if zone > 1.25 * radius {
            if near < zone {
                let sy: f64 = if mouse.y < room.mid_y() { 1.0 } else { -1.0 };
                self.corner = Some(sy.atan2(if mouse.x < room.mid_x() { 1.0 } else { -1.0 }));
            } else if near > zone + 0.3 * radius { self.corner = None }
        } else { self.corner = None }
        let goal = self.corner.unwrap_or(HOME);
        if let Some(last) = self.anchor {
            // Return to the preferred side by distance travelled. Jitter
            // must never rotate the target.
            let travel = distance(mouse, last);
            let dead_band = (0.08 * size).max(5.0);
            if travel > dead_band {
                let turn = angle(goal - self.heading);
                let step = if self.corner.is_none() { 0.7 / radius } else { 3.8 / zone } * (travel - dead_band);
                self.heading += step.min(turn.max(-step));
                self.anchor = Some(mouse + (last - mouse) * (dead_band / travel));
            }
        } else { self.anchor = Some(mouse); self.heading = goal }
        // Turn before hitting the tangent, where moving a circle by one
        // point could otherwise displace the goal by ten.
        let (mut ux, mut uy) = (self.heading.cos(), self.heading.sin());
        let xr = if ux > 0.0 { room.max_x() - mouse.x } else { mouse.x - room.x } / radius;
        let yr = if uy > 0.0 { room.max_y() - mouse.y } else { mouse.y - room.y } / radius;
        let bend_x = bound(1.56 - xr, 0.0, 0.56);
        let bend_y = bound(1.56 - yr, 0.0, 0.56);
        let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
        if uy.abs() < bend_x {
            uy = sign(uy) * bend_x;
            ux = sign(ux) * (1.0 - uy * uy).sqrt();
        } else if ux.abs() < bend_y {
            ux = sign(ux) * bend_y;
            uy = sign(uy) * (1.0 - ux * ux).sqrt();
        }
        let desired = pt(mouse.x + radius * ux, mouse.y + radius * uy);

        // A hit test can alternate between a button and its label. Keep its
        // bounds until the pointer actually leaves the control.
        let old = self.control;
        let relevant = |r: &Rect| r.w > 0.0 && r.h > 0.0 && r.h <= 164.0 && r.w * r.h < 0.22 * display.w * display.h
            && (r.w <= (4.0 * size).max(360.0) || r.h <= 62.0) && r.inset(-8.0, -8.0).contains(mouse);
        self.control = avoid.filter(relevant).or(old.filter(|r| r.inset(-8.0, -8.0).contains(mouse)));
        if let Some(last) = self.last {
            if old == self.control && last.0 == mouse && last.1 == size { return last.2 }
        }
        let mut s = Search { mouse, desired, radius, ux, uy, best: desired, cost: f64::INFINITY };
        let (l, r, b, t) = (room.x, room.max_x(), room.y, room.max_y());
        if let Some(o) = self.control.map(|c| c.inset(-half - 3.0, -half - 3.0)).filter(|o| o.intersects(&room)) {
            s.area(l, r, b, t.min(o.y));
            s.area(l, r, b.max(o.max_y()), t);
            s.area(l, r.min(o.x), b, t);
            s.area(l.max(o.max_x()), r, b, t);
        }
        // Full clearance may be impossible. The pointer mask still applies.
        if !s.cost.is_finite() || distance(s.best, mouse) > 2.2 * radius {
            s.cost = f64::INFINITY;
            s.area(l, r, b, t);
        }
        self.last = Some((mouse, size, s.best));
        self.heading = (s.best.y - mouse.y).atan2(s.best.x - mouse.x);
        s.best
    }

    /// Fade when the cursor sits on her. `cursor` is relative to the sprite.
    pub fn opacity(cursor: Point, side: f64, petting: f64) -> f64 {
        let d = (cursor.x - side / 2.0).hypot(cursor.y - side / 2.0) / side;
        let cleared = 0.24 + 0.76 * smooth((d - 0.12) / 0.52);
        cleared + (1.0 - cleared) * 0.96 * unit(petting)
    }
}
