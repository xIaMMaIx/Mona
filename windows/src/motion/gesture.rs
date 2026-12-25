//! Input recognisers: tap rhythms, circles, shakes, wheel, sight and hover.
//! Each one owns its history and never touches the cat's position.
use crate::geom::*;
use crate::pose::*;
use std::f64::consts::PI;

const NEVER: f64 = f64::NEG_INFINITY;

/// Losing the pointer behind her starts a search. A far click starts a leap.
#[derive(Clone, Debug)]
pub struct Sight {
    pub phase: Hunt,
    pub since: f64,
    pub last_seen: Option<Point>,
    pub aim: Option<f64>,
    pub glance: V3,
    pub progress: f64,
    pub landing: Option<Point>,
    next_jump: f64,
    heading: f64,
    side: f64,
    span: f64,
    visible_since: Option<f64>,
    rearm: f64,
    samples: Vec<(f64, Point)>,
}
impl Default for Sight {
    fn default() -> Self {
        Sight { phase: Hunt::Tracking, since: 0.0, last_seen: None, aim: None, glance: V3::ZERO, progress: 0.0,
                landing: None, next_jump: -100.0, heading: 0.0, side: 1.0, span: 1.0, visible_since: None,
                rearm: -100.0, samples: Vec::new() }
    }
}
impl Sight {
    pub fn reset(&mut self, point: Point, now: f64) {
        self.phase = Hunt::Tracking;
        self.last_seen = Some(point);
        self.samples.clear();
        self.aim = None;
        self.landing = None;
        self.glance = V3::ZERO;
        self.visible_since = None;
        self.progress = 0.0;
        self.rearm = now + 0.18;
    }

    pub fn leap(&mut self, point: Point, body: Point, size: f64, max_speed: f64, now: f64) -> bool {
        let d = distance(body, point);
        if now < self.next_jump || d <= (1.20 * size).max(49.0) { return false }
        self.reset(point, now);
        // Land on the near side, even when the usual perch is beyond the click.
        let reach = d - (0.76 * size).max(21.0 + 0.33 * size);
        let k = reach.min(size * 1.68).min(max_speed * 0.22) / d;
        self.landing = Some(body + (point - body) * k);
        self.aim = Some((point.x - body.x).atan2(body.y - point.y));
        self.phase = Hunt::Pouncing;
        self.since = now;
        self.next_jump = now + 0.78;
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn scan(&mut self, point: Point, body: Point, yaw: f64, gaze: f64, now: f64, size: f64, enabled: bool) {
        if self.phase == Hunt::Pouncing {
            self.progress = unit((now - self.since) / 0.55);
            if self.progress >= 1.0 { self.reset(point, now) }
            return;
        }
        if !enabled { self.reset(point, now); return }
        let bearing = (point.x - body.x).atan2(body.y - point.y);
        let offset = angle(bearing - yaw - gaze).abs();
        let range = distance(point, body);
        if self.phase == Hunt::Spotted {
            self.progress = unit((now - self.since) / 0.21);
            self.last_seen = Some(point);
            if self.progress >= 1.0 { self.reset(point, now); self.rearm = now + 1.25 }
            return;
        }
        if self.phase == Hunt::Tracking {
            // Integrate a short arc of the mouse path, not just the last
            // event, for the same threshold on 30 and 120 Hz displays.
            self.samples.retain(|s| now - s.0 <= 0.145);
            let lost = self.samples.first().map(|s| s.1).filter(|&old| {
                now >= self.rearm && range > (0.72 * size).max(40.0) && offset > 2.05
                    && distance(old, point) > (0.71 * size).max(56.0)
                    && angle(bearing - (old.x - body.x).atan2(body.y - old.y)).abs() > 1.20
            });
            let Some(old) = lost else {
                self.last_seen = Some(point);
                self.samples.push((now, point));
                if self.samples.len() > 48 { self.samples.remove(0); }
                return;
            };
            self.phase = Hunt::Checking;
            self.since = now;
            self.heading = yaw;
            self.last_seen = Some(old);
            self.samples.clear();
            // Seed once at the loss, keeping replays deterministic.
            self.side = if (now * 47.8 + body.y * 0.031).sin() > 0.0 { 1.0 } else { -1.0 };
            self.span = 1.0 + 0.18 * (now * 25.7 + body.x * 0.06).cos();
        }
        let t = now - self.since;
        self.phase = if t < 0.17 { Hunt::Checking } else { Hunt::Searching };
        self.progress = unit(t / 2.18);
        // A beat of uncertainty, a short glance, a wide sweep, then a second
        // look over the opposite shoulder. Eyes lead the feet.
        let a = smooth((t - 0.14) / 0.24);
        let b = smooth((t - 0.50) / 0.42);
        let c = smooth((t - 1.13) / 0.49);
        let d = smooth((t - 1.78) / 0.38);
        let look = self.side * (0.82 * self.span * a - (0.82 * self.span + 1.72) * b + 3.36 * c - 1.64 * d);
        self.aim = Some(angle(self.heading + look));
        let dart = self.side * (smooth((t - 0.06) / 0.15) - 2.0 * smooth((t - 0.43) / 0.17)
            + 2.0 * smooth((t - 1.05) / 0.16) - smooth((t - 1.69) / 0.21));
        self.glance = v3((0.46 * dart) as f32, (0.11 + 0.14 * (t * 8.0).cos()) as f32, (0.22 * dart) as f32);
        if !(offset < 1.14 || range < 0.4 * size) { self.visible_since = None }
        else if self.visible_since.is_none() { self.visible_since = Some(now) }
        // Bound the search if the mouse is deliberately kept behind her.
        if t >= 2.18 || (t >= 0.18 && now - self.visible_since.unwrap_or(now) > 0.045) {
            self.phase = Hunt::Spotted;
            self.since = now;
            self.progress = 0.0;
            self.last_seen = Some(point);
            self.aim = Some(bearing);
            self.glance = v3(0.0, 0.24, 0.0);
        }
    }
}

/// Clicks cause an immediate paw tap. In parallel, a bounded history of
/// recent down edges lets a third click change the ending of a phrase.
#[derive(Clone, Debug)]
pub struct Rhythm {
    beats: Vec<(f64, Pose)>,
    anchor: Option<Point>,
    hold: Option<f64>,
    chord: Option<f64>,
    release: Trick,
    pub active: Trick,
    pub began: f64,
    pub side: f64,
    rearm: f64,
    pub progress: f64,
}
impl Default for Rhythm {
    fn default() -> Self {
        Rhythm { beats: Vec::new(), anchor: None, hold: None, chord: None, release: Trick::None,
                 active: Trick::None, began: 0.0, side: 1.0, rearm: 0.0, progress: 0.0 }
    }
}
impl Rhythm {
    pub fn clear(&mut self) {
        self.beats.clear();
        self.anchor = None;
        self.hold = None;
        self.chord = None;
        self.active = Trick::None;
        self.release = Trick::None;
        self.progress = 0.0;
    }

    pub fn tap(&mut self, pose: Pose, point: Option<Point>, now: f64) {
        if self.active != Trick::None { self.clear(); self.rearm = now + 0.20 }
        if now < self.rearm { return }
        if self.beats.last().is_some_and(|b| now - b.0 > 0.32) { self.clear() }
        if let (Some(a), Some(p)) = (self.anchor, point) {
            if distance(a, p) > 23.0 { self.clear() }
        }
        if self.anchor.is_none() { self.anchor = point }
        if pose == Pose::Both { self.beats.clear(); return }
        if self.beats.len() == 6 { self.beats.remove(0); }
        self.beats.push((now, pose));
    }

    fn ending(&self) -> Trick {
        if self.release != Trick::None { return self.release }
        let b = &self.beats;
        let n = b.len();
        if n < 3 { return Trick::None }
        if n >= 6 && b[n - 1].0 - b[0].0 <= 0.74 && b.iter().all(|x| x.1 == Pose::Left) { return Trick::Flop }
        let last = [b[n - 3].1, b[n - 2].1, b[n - 1].1];
        if last[0] == last[1] {
            return if last[1] != last[2] { Trick::CatchAir }
                else if last[2] == Pose::Left { Trick::Knead } else { Trick::Peek };
        }
        if n >= 4 && b[n - 4].1 != last[0] && last[0] == last[2] { return Trick::Dance }
        Trick::None
    }

    pub fn tick(&mut self, now: f64, point: Point, mask: u32, blocked: bool, demo: Option<Trick>) {
        if blocked { self.clear(); return }
        if self.anchor.is_some_and(|a| distance(a, point) > 23.0) { self.clear() }
        if self.active != Trick::None {
            self.progress = unit((now - self.began) / self.active.duration());
            if self.progress >= 1.0 || mask != 0 { self.clear() }
            if demo.is_none() { return }
        }
        if demo.is_none() && now < self.rearm { return }
        if mask == 3 {
            self.chord.get_or_insert(now);
            self.hold = None;
            self.release = Trick::None;
        } else if mask == 1 && self.chord.is_none() {
            self.hold.get_or_insert(now);
        } else if mask == 0 {
            if self.chord.is_some_and(|c| now - c >= 0.065) { self.release = Trick::Hug }
            else if self.hold.is_some_and(|h| now - h >= 0.62 && now - h < 3.0) { self.release = Trick::Bounce }
            self.hold = None;
            self.chord = None;
        } else { self.hold = None }
        let silence = now - self.beats.last().map_or(now, |b| b.0);
        if !(demo.is_some() || (mask == 0 && (self.release != Trick::None || silence >= 0.235))) { return }
        let next = demo.unwrap_or_else(|| self.ending());
        if next == Trick::None {
            if silence > 0.32 { self.clear() }
            return;
        }
        let last = self.beats.last().map(|b| b.1);
        self.clear();
        self.side = if last == Some(Pose::Left) { -1.0 } else { 1.0 };
        self.active = next;
        self.began = now;
        self.anchor = Some(point);
        self.rearm = now + next.duration() + 0.25;
    }
}

/// Latch a meaningful dwell once per change.
#[derive(Clone, Debug)]
pub struct Notice {
    candidate: Interest,
    consumed: Interest,
    pub active: Interest,
    since: f64,
    start: f64,
    pub emphasis: f64,
    pub expression: V3,
}
impl Default for Notice {
    fn default() -> Self {
        Notice { candidate: Interest::Plain, consumed: Interest::Plain, active: Interest::Plain,
                 since: 0.0, start: -100.0, emphasis: 0.0, expression: V3::ZERO }
    }
}
impl Notice {
    pub fn observe(&mut self, input: Interest, now: f64, available: bool) -> Option<(Pose, f64)> {
        use Interest::*;
        if self.candidate != input { self.candidate = input; self.since = now }
        let stable = now - self.since >= if input == App { 0.08 } else { 0.16 };
        if stable && self.candidate == Plain { self.consumed = Plain }
        if !available || (stable && self.active != self.candidate) || now - self.start >= self.active.duration() {
            self.active = Plain;
        }
        if available && stable && self.candidate != self.consumed && self.candidate != Plain && now - self.start >= 0.38 {
            self.active = self.candidate;
            self.consumed = self.candidate;
            self.start = now;
        }
        self.expression = V3::ZERO;
        self.emphasis = 0.0;
        if self.active == Plain { return None }
        let age = now - self.start;
        let p = unit(age / self.active.duration());
        self.emphasis = smooth(p * 5.0) * smooth((1.0 - p) * 5.0);
        let sweep = (p * PI * 2.0).sin() as f32;
        self.expression = match self.active {
            Text => v3(0.16 * sweep, 0.03, 0.04),
            Help => v3(0.04, 0.13, 0.44 + 0.09 * sweep),
            Menu => v3(-0.24 * sweep, 0.32, -0.12),
            App => v3(0.51 * sweep, 0.18, 0.13 * sweep),
            Crosshair => v3(0.0, -0.22, -0.18),
            Forbidden => v3(0.45 * (p as f32 * 12.57).sin(), 0.06, 0.0),
            Close => v3(0.21, 0.22, -0.27),
            Dock | Icon => v3(0.0, -0.10, 0.23),
            Zoom | Copy => v3(0.0, 0.26, 0.10),
            Grab => v3(0.0, -0.16, 0.13),
            _ => V3::ZERO,
        } * self.emphasis as f32;
        let clock = match self.active {
            Minimize => (0.12 + 0.64 * (p * PI).sin()) * Pose::Lie.seconds(),
            Grab | Forbidden | Close => p * Pose::Brake.seconds(),
            _ => age,
        };
        Some((self.active.pose(), clock))
    }
}

/// An orbit has coherent angular travel about a stable, fitted centre.
/// Fit short windows first so tiny fast circles and slow wide ones both work.
#[derive(Clone, Debug)]
pub struct Orbit {
    pub center: Option<Point>,
    radius: f64,
    pub progress: f64,
    pub side: f64,
    pub rate: f64,
    samples: Vec<(f64, Point)>,
    last: Option<Point>,
    changed: f64,
    examined: f64,
    waiting: bool,
}
impl Default for Orbit {
    fn default() -> Self {
        Orbit { center: None, radius: 0.0, progress: 0.0, side: 1.0, rate: 0.0, samples: Vec::new(),
                last: None, changed: -100.0, examined: -100.0, waiting: false }
    }
}
impl Orbit {
    pub fn clear(&mut self) { *self = Orbit::default() }
    pub fn pause(&mut self, t: f64) {
        self.clear();
        self.waiting = true;
        self.changed = t;
    }
    pub fn suppress(&mut self, p: Point, t: f64) {
        if self.last.is_none_or(|l| distance(l, p) > 0.65) { self.changed = t; self.last = Some(p) }
    }
    /// True once enough revolutions have been completed to fall over.
    pub fn tick(&mut self, p: Point, t: f64, stamina: f64) -> bool {
        let previous = self.last.unwrap_or(p);
        let moved = distance(previous, p) > 0.65;
        let rest = t - self.changed;
        if self.waiting && rest > 0.45 { self.waiting = false }
        if moved || self.last.is_none() { self.last = Some(p); self.changed = t }
        if self.waiting { return false }
        if rest > 0.32 { self.center = None; self.samples.clear(); self.progress = 0.0 }
        if let Some(c) = self.center {
            if !moved { return false }
            let extent = distance(p, c);
            let a = angle((p.y - c.y).atan2(p.x - c.x) - (previous.y - c.y).atan2(previous.x - c.x));
            if extent < self.radius * 0.38 || extent > self.radius * 1.7 || a.abs() > 1.6 {
                self.clear();
                return false;
            }
            self.progress += self.side * a;
            if self.progress < 3.1 { self.clear() }
            return self.progress >= (1.28 + 0.54 * stamina) * 2.0 * PI;
        }
        if !moved && !self.samples.is_empty() { return false }
        if self.samples.last().is_some_and(|q| distance(q.1, p) < 2.0 && t - q.0 < 0.04) { return false }
        self.samples.push((t, p));
        let n = self.samples.len();
        let stale = self.samples.iter().enumerate().take_while(|(i, s)| n - i > 660 || t - s.0 > 5.0).count();
        self.samples.drain(..stale);
        if self.samples.len() < 8 || t - self.examined <= 0.045 { return false }
        self.examined = t;
        for window in [0.33, 0.51, 0.78, 1.13, 1.69, 2.52, 3.78, 5.0] {
            let start = self.samples.iter().rposition(|s| t - s.0 > window).map_or(0, |i| i + 1);
            let path = &self.samples[start..];
            if path.len() < 8 { continue }
            // A centered least-squares circle is insensitive to the origin.
            let n = path.len() as f64;
            let mut mean = Point::ZERO;
            for s in path { mean = pt(mean.x + s.1.x / n, mean.y + s.1.y / n) }
            let (mut xx, mut yy, mut xy, mut rx, mut ry) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for s in path {
                let (x, y) = (s.1.x - mean.x, s.1.y - mean.y);
                let r = x * x + y * y;
                xx += x * x; yy += y * y; xy += x * y; rx += x * r; ry += y * r;
            }
            let det = xx * yy - xy * xy;
            if det < 0.025 * (xx + yy) * (xx + yy) || det <= 0.0 { continue }
            let c = pt(mean.x + 0.5 * (yy * rx - xy * ry) / det, mean.y + 0.5 * (xx * ry - xy * rx) / det);
            let (mut travel, mut turns, mut r, mut r2) = (0.0, 0.0, 0.0, 0.0);
            let (mut shortest, mut longest, mut widest) = (f64::INFINITY, 0.0f64, 0.0f64);
            let first = path[0];
            let mut before = (first.1.y - c.y).atan2(first.1.x - c.x);
            for s in path {
                let d = distance(s.1, c);
                r += d / n;
                r2 += d * d / n;
                shortest = shortest.min(d);
                longest = longest.max(d);
                let next = (s.1.y - c.y).atan2(s.1.x - c.x);
                let step = angle(next - before);
                widest = widest.max(step.abs());
                travel += step.abs();
                turns += step;
                before = next;
            }
            let speed = turns.abs() / (t - first.0).max(0.001);
            if r >= 15.0 && r2 - r * r < 0.065 * r * r && shortest >= 0.58 * longest && widest < 1.45
                && turns.abs() >= 3.25 + 1.10 * stamina && turns.abs() >= 0.86 * travel && speed >= 1.1 {
                self.center = Some(c);
                self.radius = r;
                self.progress = turns.abs();
                self.side = if turns > 0.0 { 1.0 } else { -1.0 };
                self.rate = speed;
                return false;
            }
        }
        false
    }
}

/// Follow the content with the head and ears. One deliberate flick can lift
/// a paw. A long scroll never turns into a string of swats.
#[derive(Clone, Debug)]
pub struct Wheel {
    last: f64,
    pending: Point,
    velocity: Point,
    look: Point,
    posture: Pose,
    reach: Option<(f64, f32)>,
    pub response: V4,
}
impl Default for Wheel {
    fn default() -> Self {
        Wheel { last: NEVER, pending: Point::ZERO, velocity: Point::ZERO, look: Point::ZERO,
                posture: Pose::Idle, reach: None, response: V4::ZERO }
    }
}
impl Wheel {
    pub fn has_input(&self) -> bool { self.pending != Point::ZERO }

    pub fn add(&mut self, delta: Point, now: f64, pose: Pose) {
        if now - self.last > 0.62 {
            *self = Wheel::default();
            self.posture = if pose == Pose::Sleep { Pose::Sleep } else if pose.at_rest() { Pose::Sit } else { Pose::Idle };
        }
        if now - self.last > 0.32 && self.reach.is_some_and(|r| now - r.0 > 0.72) { self.reach = None }
        self.last = now;
        self.pending = self.pending + pt(bound(delta.x, -600.0, 600.0), bound(delta.y, -600.0, 600.0));
    }

    pub fn tick(&mut self, now: f64, dt: f64, yaw: f64, blocked: bool) -> Option<Pose> {
        if !self.last.is_finite() { return None }
        let quiet = now - self.last;
        if blocked || quiet > 0.62 || (!self.has_input() && self.velocity == Point::ZERO && self.look == Point::ZERO) {
            *self = Wheel::default();
            return None;
        }
        // Signed samples cancel before filtering.
        let h = dt.max(1.0 / 240.0);
        let retain = (-h / 0.105).exp();
        self.velocity = self.velocity * retain + self.pending * ((1.0 - retain) / h);
        self.pending = Point::ZERO;
        let speed = self.velocity.len();
        let target = self.velocity * (1.0 / (280.0 + speed));
        self.look = self.look + (target - self.look) * (1.0 - (-h / 0.069).exp());
        if self.posture != Pose::Sleep && self.reach.is_none() && speed > 660.0 && quiet < 0.10 {
            // Choose the near foreleg once, even if the gesture reverses.
            self.reach = Some((now, if yaw.sin() < 0.0 { 1.0 } else { -1.0 }));
        }
        let age = now - self.reach.map_or(now, |r| r.0);
        let lift = smooth((age - 0.045) / 0.18) * (1.0 - smooth((age - 0.25) / 0.26));
        let settle = 1.0 - smooth((quiet - 0.34) / 0.28);
        self.response = v4((self.look.x * settle) as f32, (self.look.y * settle) as f32, lift as f32,
                           self.reach.map_or(0.0, |r| r.1));
        Some(self.posture)
    }
}

/// Judge entire straight strokes, not the number of mouse events.
#[derive(Clone, Debug)]
pub struct Shake {
    history: Vec<Stroke>,
    stroke: Option<Stroke>,
    last: f64,
    gentle: bool,
}
#[derive(Clone, Copy, Debug)]
struct Stroke { from: Point, to: Point, duration: f64, path: f64 }
impl Stroke {
    fn at(p: Point) -> Self { Stroke { from: p, to: p, duration: 0.0, path: 0.0 } }
    fn length(&self) -> f64 { distance(self.from, self.to) }
    fn middle(&self) -> Point { (self.from + self.to) * 0.5 }
}
impl Default for Shake {
    fn default() -> Self { Shake { history: Vec::new(), stroke: None, last: -100.0, gentle: false } }
}
impl Shake {
    pub fn tick(&mut self, previous: Point, p: Point, t: f64, dt: f64) -> Option<(Pose, Point, f64)> {
        if t - self.last > 0.35 { *self = Shake::default() }
        if !(dt > 0.0 && dt < 0.32 && distance(previous, p) > 0.0) { return None }
        if self.stroke.is_none() { self.stroke = Some(Stroke::at(previous)); self.last = t - dt }
        let mut s = self.stroke?;
        let d = distance(s.to, p);
        if d < 2.5 { return None }
        let diff = (s.to - s.from).dot(p - s.to);
        if s.length() >= 7.0 && diff < -0.78 * s.length() * d {
            if self.history.len() == 3 { self.history.remove(0); }
            self.history.push(s);
            s = Stroke::at(s.to);
        }
        s.duration += if self.last < 0.0 { dt } else { t - self.last };
        s.path += d;
        s.to = p;
        self.stroke = Some(s);
        self.last = t;
        if self.history.len() < 2 || s.length() < 7.0 { return None }
        let mut all = self.history.clone();
        all.push(s);
        let path: f64 = all.iter().map(Stroke::length).sum();
        let elapsed: f64 = all.iter().map(|s| s.duration).sum();
        let longest = all.iter().map(Stroke::length).fold(0.0, f64::max);
        let shortest = all.iter().map(Stroke::length).fold(f64::INFINITY, f64::min);
        if !(shortest >= longest * 0.36 && all.iter().all(|s| s.path < s.length() * 1.31 + 2.0)
            && distance(all[0].middle(), s.middle()) < longest * 0.40) { return None }
        if all.len() == 4 && path >= 220.0 && elapsed < 1.0 && path / elapsed >= 1100.0
            && all.iter().all(|s| s.length() / s.duration >= 420.0) {
            return Some((Pose::Dizzy, all[1].middle(), longest));
        }
        if !self.gentle && (0.45..=2.6).contains(&elapsed) && path / elapsed >= 40.0 && path / elapsed < 1100.0
            && longest <= 200.0 && all.iter().all(|s| (0.06..=0.36).contains(&s.duration)) {
            self.gentle = true;
            return Some((Pose::Purr, all[0].middle(), (longest * 1.2).max(55.0)));
        }
        None
    }
}
