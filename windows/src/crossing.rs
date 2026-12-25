//! Jumping between displays. The pointer can already be on another display
//! while the cat is still running across the first one.
use crate::geom::*;
use crate::motion::{max_speed, Carry};
use crate::pose::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayEdge { Left, Right, Bottom, Top }
use DisplayEdge::*;
impl DisplayEdge {
    fn opposite(self) -> Self { match self { Left => Right, Right => Left, Bottom => Top, Top => Bottom } }
    fn horizontal(self) -> bool { matches!(self, Left | Right) }
    fn normal(self) -> Point {
        match self { Left => pt(-1.0, 0.0), Right => pt(1.0, 0.0), Bottom => pt(0.0, -1.0), Top => pt(0.0, 1.0) }
    }
    /// The common side of adjacent displays, or the dominant axis of a gap.
    fn between(a: Rect, b: Rect) -> Self {
        let gap_x = (a.x - b.max_x()).max(b.x - a.max_x());
        let gap_y = (a.y - b.max_y()).max(b.y - a.max_y());
        if gap_x >= gap_y { if b.mid_x() > a.mid_x() { Right } else { Left } }
        else if b.mid_y() > a.mid_y() { Top } else { Bottom }
    }
    fn point(self, mouse: Point, screen: Rect, size: f64) -> Point {
        let r = screen.room(size);
        let p = r.clamp(mouse);
        match self { Left => pt(r.x, p.y), Right => pt(r.max_x(), p.y), Bottom => pt(p.x, r.y), Top => pt(p.x, r.max_y()) }
    }
    fn inset(self, p: Point, screen: Rect) -> f64 { (self.point(p, screen, 0.0) - p).dot(self.normal()) }
}

/// Path and pose for a single crossing sample. The window is pinned to this
/// display, even when the body is already outside it.
#[derive(Clone, Debug)]
pub struct EdgeFrame {
    pub screen: Rect,
    pub visible: Rect,
    pub center: Point,
    pub moment: Moment,
    pub carry: Carry,
}

#[derive(Clone, Debug)]
struct EdgePath {
    screen: Rect,
    visible: Rect,
    edge: DisplayEdge,
    start: f64,
    size: f64,
    origin: Point,
    end: Point,
    duration: f64,
    incoming: bool,
    source: Moment,
    carry: Carry,
}

fn turn(a: f64, b: f64, x: f64) -> f64 { angle(a + angle(b - a) * x) }

impl EdgePath {
    fn needs_reentry(&self, p: Point) -> bool {
        let r = self.visible.room(self.size).inset(-0.001, -0.001);
        p.x < r.x || p.x > r.max_x() || p.y < r.y || p.y > r.max_y()
    }

    #[allow(clippy::too_many_arguments)]
    fn out_of((screen, visible): (Rect, Rect), edge: DisplayEdge, seam: Point, now: f64, size: f64, position: Point,
              moment: &Moment, carry: Carry) -> Self {
        let end = edge.point(seam, screen, size) + edge.normal() * (size * 1.02);
        let d = distance(end, position);
        let limit = max_speed(size) * if carry.exhausted { 0.25 } else { 0.98 };
        let speed = limit.min(size * (4.35 + 3.55 * smooth(d / size - 1.7)));
        // Ramp from rest, then keep running through the edge.
        let duration = (d / speed + if moment.pose.is_gait() { 0.018 } else { 0.068 }).max(0.23);
        EdgePath { screen, visible, edge, start: now, size, origin: position, end, duration, incoming: false, source: moment.clone(), carry }
    }

    fn into((screen, visible): (Rect, Rect), edge: DisplayEdge, seam: Point, now: f64, size: f64, carry: Carry, from: Option<Point>) -> Self {
        let r = visible.room(size);
        let mut border = edge.point(seam, screen, size);
        if edge.horizontal() { border.y = r.y.max(r.y.max(r.max_y() - size * 0.28).min(border.y)) }
        else { border.x = bound(border.x, r.x, r.max_x()) }
        let n = edge.normal();
        let origin = from.unwrap_or(border + n * (size * 1.02));
        let reach = if carry.exhausted { 1.10 } else { 1.39 } * size;
        let end = r.clamp(origin - n * (reach + size * 0.52));
        EdgePath { screen, visible, edge, start: now, size, origin, end, duration: if carry.exhausted { 0.63 } else { 0.53 },
                   incoming: true, source: Moment::new(Pose::Idle, 0.0, 0.0), carry }
    }

    fn sample(&self, now: f64, carry: Carry) -> EdgeFrame {
        let elapsed = (now - self.start).max(0.0);
        let u = (elapsed / self.duration).min(1.0);
        let d = distance(self.end, self.origin);
        let n = self.edge.normal();
        // Flight geometry uses the takeoff snapshot, with the current mood.
        let mut state = Carry { mood: carry.mood, ..self.carry };
        let (part, m);
        if self.incoming {
            // Ballistic travel up to forepaw contact, then the feet absorb
            // the remaining distance in sync with the skeleton.
            let flight = (u / 0.66).min(1.0);
            let contact = if self.edge.horizontal() { 0.09 } else { 0.09 * 0.37461 };
            let residual = (contact * self.size / d.max(1.0)).min(0.12);
            part = if u < 0.66 {
                let slope = (13.2 * residual / (1.0 - residual).max(0.01)).min(1.0);
                (1.0 - residual) * flight * (1.0 + (1.0 - slope) * (1.0 - flight))
            } else { 1.0 - residual * ((0.76 - u) / 0.10).max(0.0).powi(2) };
            let mut pose = Moment::new(Pose::Idle, elapsed, (-n.x).atan2(n.y));
            pose.edge_leap = u as f32;
            let height = if self.carry.exhausted { 0.15 } else { 0.25 } * if self.edge.horizontal() { 1.0 } else { 0.52 };
            pose.edge_height = height * 4.0 * flight * (1.0 - flight);
            m = pose;
        } else {
            let ramp = (self.duration * 0.65).min(if self.source.pose.is_gait() { 0.036 } else { 0.136 });
            let travel = if elapsed < ramp { 0.5 * elapsed * elapsed / ramp } else { elapsed - ramp * 0.5 };
            part = (travel / (self.duration - 0.5 * ramp)).min(1.0);
            let bearing = (self.end.x - self.origin.x).atan2(self.origin.y - self.end.y);
            let blend = smooth(elapsed / 0.112);
            let straighten = smooth(1.0 - (d * (1.0 - part) - self.size * 0.5).max(0.0) / (1.48 * self.size));
            let yaw = turn(self.source.yaw, turn(bearing, n.x.atan2(-n.y), straighten), blend);
            let gait = if self.carry.exhausted { Pose::Trot } else if d > self.size * 2.15 { Pose::Sprint } else { Pose::Run };
            let cycles = (d / self.size / if gait == Pose::Trot { 0.58 } else { 0.94 }).min(4.55 * self.duration);
            state.phase = (self.carry.phase + cycles * part) % 1.0;
            let mut pose = Moment::new(gait, gait.seconds() * state.phase, yaw);
            pose.previous = Some(self.source.pose);
            pose.previous_time = self.source.time;
            pose.blend = blend;
            pose.stride_scale = 1.10;
            m = pose;
        }
        let mut center = self.origin + (self.end - self.origin) * part;
        center.y += self.size * m.edge_height;
        EdgeFrame { screen: self.screen, visible: self.visible, center, moment: m, carry: state }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LocalCrossing {
    home: Option<(Rect, Rect)>,
    last_mouse: Option<Point>,
    path: Option<EdgePath>,
    destination: Option<(Rect, Rect)>,
    seam: Point,
}

impl LocalCrossing {
    /// `display` is the full and the usable bounds of the pointer's display.
    pub fn step(&mut self, now: f64, mouse: Point, display: (Rect, Rect), size: f64, position: Point,
                moment: &Moment, carry: Carry) -> Option<EdgeFrame> {
        let last_mouse = self.last_mouse.replace(mouse);
        let Some(home) = self.home else { self.home = Some(display); return None };
        if let Some(trip) = &self.path {
            if trip.incoming {
                // Finish the landing before responding to another crossing.
                let frame = trip.sample(now, carry);
                if now - trip.start >= trip.duration { self.path = None }
                return Some(frame);
            }
            if display.0 == home.0 {
                // Pulling back mid-run releases normal pursuit. If a paw has
                // crossed the bezel, jump back from that exact spot.
                self.destination = None;
                let trip = self.path.take()?;
                if !trip.needs_reentry(position) { return None }
                let back = EdgePath::into(display, trip.edge, self.seam, now, size, carry, Some(position));
                let frame = back.sample(now, carry);
                self.path = Some(back);
                return Some(frame);
            }
            if now - trip.start < trip.duration { return Some(trip.sample(now, carry)) }
            let target = self.destination.take().unwrap_or(display);
            let arrival = EdgePath::into(target, trip.edge.opposite(), self.seam, now, size, carry, None);
            let frame = arrival.sample(now, carry);
            self.home = Some(target);
            self.path = Some(arrival);
            return Some(frame);
        }
        if display.0 == home.0 { self.home = Some(display); return None }
        let edge = DisplayEdge::between(home.0, display.0);
        // Intersect the last pointer segment with the boundary, and keep this
        // tangent coordinate on both displays.
        let previous = last_mouse.unwrap_or(position);
        let before = edge.inset(previous, home.0);
        let after = edge.inset(mouse, home.0);
        let t = if before > after { unit(before / (before - after)) } else { 1.0 };
        self.seam = previous + (mouse - previous) * t;
        let run = EdgePath::out_of(home, edge, self.seam, now, size, position, moment, carry);
        let frame = run.sample(now, carry);
        self.destination = Some(display);
        self.path = Some(run);
        Some(frame)
    }
}

/// Keep the window wholly inside one physical display, and translate the
/// artwork within it to clip the silhouette at the real bezel.
pub fn viewport(frame: &EdgeFrame, size: f64) -> (Rect, Point) {
    let s = frame.screen;
    let w = size.min(s.w);
    let h = s.h.min(size + if frame.moment.edge_leap >= 0.0 { (size * 0.32).ceil() } else { 0.0 });
    let x = frame.center.x - size / 2.0;
    let top = frame.center.y + size / 2.0;
    let panel = rect(bound(x.round(), s.x, s.max_x() - w), bound(top.round() - h, s.y, s.max_y() - h), w, h);
    (panel, pt(x - panel.x, panel.max_y() - top))
}
