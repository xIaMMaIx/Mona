//! Observe, then steer. A short, time-based sample history keeps the
//! reaction delay independent of the frame rate.
use super::{max_acceleration, max_speed};
use crate::geom::*;

pub struct Chase {
    pub target: Point,
    pub lock: Option<Point>,
    pub screen: Rect,
    pub now: f64,
    pub dt: f64,
    pub size: f64,
    pub snap: bool,
    pub reset_history: bool,
    pub stamina: f64,
    pub tired: bool,
    pub attention: f64,
    pub hold: bool,
    pub exact: bool,
}

#[derive(Clone, Debug)]
pub struct Pursuit {
    samples: Vec<(f64, Point)>,
    perceived: Point,
    evidence: Point,
    mean: Point,
    course_origin: Point,
    course: Option<f64>,
    last_evidence: f64,
    bearing: Point,
    locked: Option<Point>,
    pub speed: f64,
    pub limit: f64,
    pub active: bool,
    pub gap: f64,
    velocity: Point,
    pub goal: Point,
    pub reversing: bool,
    pub braking: bool,
    pub heading: Option<f64>,
    peak: f64,
    last_brake: f64,
}
impl Default for Pursuit {
    fn default() -> Self {
        let o = Point::ZERO;
        Pursuit { samples: Vec::new(), perceived: o, evidence: o, mean: o, course_origin: o, course: None,
                  last_evidence: -100.0, bearing: o, locked: None, speed: 0.0, limit: 0.0, active: false, gap: 0.0,
                  velocity: o, goal: o, reversing: false, braking: false, heading: None, peak: 0.0, last_brake: -100.0 }
    }
}

impl Pursuit {
    /// The bed is a known destination. Face it first, accelerate into a
    /// four-beat walk, then shorten the stride as the pillow approaches.
    pub fn walk_home(&mut self, center: &mut Point, goal: Point, size: f64, weary: bool, age: f64, dt: f64) {
        self.goal = goal;
        let d = goal - *center;
        self.gap = d.len();
        self.limit = size * if weary { 0.59 } else { 0.76 };
        let departure = smooth((age - 0.12) / 0.32);
        let arrival = (self.gap / (0.36 * size)).min(1.0).sqrt();
        let step = self.gap.min(self.limit * departure * arrival * dt);
        *center = *center + d * (step / self.gap.max(1e-8));
        self.gap -= step;
        self.active = self.gap > 0.0001;
        if self.active { self.heading = Some(d.x.atan2(-d.y)) }
        self.speed = if self.active && dt > 0.0 { step / dt } else { 0.0 };
        self.velocity = Point::ZERO;
        if !self.active { *center = goal }
        // Seed a fresh pursuit at this point if the trip is cancelled.
        self.mean = *center;
        self.evidence = *center;
        self.course_origin = *center;
        self.perceived = *center;
    }

    fn delayed(&mut self, time: f64) -> Point {
        let stale = self.samples.windows(2).take_while(|w| w[1].0 <= time).count();
        self.samples.drain(..stale);
        match self.samples[..] {
            [] => self.perceived,
            [a, b, ..] if time > a.0 => a.1 + (b.1 - a.1) * unit((time - a.0) / (b.0 - a.0).max(1e-8)),
            [a, ..] => a.1,
        }
    }

    pub fn step(&mut self, center: &mut Point, c: &Chase) {
        let (now, dt, size, screen) = (c.now, c.dt, c.size, c.screen);
        let top = max_speed(size);
        let accel = max_acceleration(size);
        self.limit = top * if c.tired { 0.25 } else { 0.82 + 0.18 * smooth((c.stamina - 0.18) / 0.34) };
        self.braking = false;
        self.reversing = false;
        self.heading = None;
        if c.snap || c.reset_history {
            *self = Pursuit { limit: self.limit, ..Default::default() };
            if c.snap { *center = c.lock.unwrap_or(c.target) }
            self.perceived = *center;
            self.evidence = *center;
            self.mean = *center;
            self.course_origin = *center;
            self.samples = vec![(now - dt - 0.2, *center)];
        }
        // Stop within reach of the fitted circle. If the cursor has already
        // crossed the screen, turn here instead of warping to it.
        if let Some(lock) = c.lock {
            if self.locked.is_none() {
                let v = self.velocity.len();
                let stop = *center + self.velocity * (v / (2.0 * accel));
                let k = (0.15 * top / distance(lock, stop).max(0.01)).min(1.0);
                self.locked = Some(stop + (lock - stop) * k);
            }
        } else if self.locked.take().is_some() {
            self.perceived = *center;
            self.samples = vec![(now - 0.3, *center), (now - 1e-6, *center)];
            self.peak = 0.0;
        }
        if self.samples.last().is_some_and(|s| s.0 == now) { self.samples.pop(); }
        self.samples.push((now, c.target));
        if self.samples.len() > 96 { self.samples.drain(..self.samples.len() - 96); }
        let delay = 0.060 + 0.034 * (1.0 - c.attention);
        let steps = ((dt * 180.0).ceil() as usize).max(1);
        let h = dt / steps as f64;
        let start_gate = bound(0.07 * size, 5.0, 7.0);
        for j in 1..=steps {
            let clock = now - dt + h * j as f64;
            let point = self.delayed(clock - delay);
            self.perceived = self.perceived + (point - self.perceived) * (1.0 - (-h / 0.046).exp());
            let raw = self.locked.unwrap_or(if c.hold { *center } else if c.exact { c.target } else { self.perceived });
            self.goal = screen.clamp(raw);
            let d = self.goal - *center;
            self.gap = d.len();
            // A noisy hand can keep reporting motion after a stop. Only
            // coherent travel of the local mean renews the chase.
            self.mean = self.mean + (self.goal - self.mean) * (1.0 - (-h / 0.155).exp());
            if distance(self.mean, self.evidence) > 2.05 {
                self.evidence = self.mean;
                self.last_evidence = clock;
            }
            if distance(self.mean, self.course_origin) > 3.5 {
                self.course = Some((self.mean.x - self.course_origin.x).atan2(self.course_origin.y - self.mean.y));
                self.course_origin = self.mean;
            }
            let direct = c.exact || self.locked.is_some();
            let settled = !direct && self.gap < start_gate && clock - self.last_evidence > 0.54;
            let acquired = self.gap > start_gate && (distance(self.mean, *center) > 2.7 || self.gap > start_gate * 2.0);
            if !self.active && if direct { self.gap > 0.25 } else { acquired } {
                self.active = true;
                self.last_evidence = clock;
                self.peak = 0.0;
                self.bearing = Point::ZERO;
            }
            if !self.active { continue }
            let v = self.velocity.len();
            if v > 95.0 && self.gap > (0.3 * size).max(26.0) && d.dot(self.velocity) < -0.74 * v * self.gap {
                self.reversing = true;
            }
            // A distance-dependent arrival speed leaves room to stop. The
            // acceleration budget also covers braking and turning.
            let response = if direct { 15.0 } else { 3.35 + (4.65 + 2.5 * c.attention) * smooth((self.gap - 5.0) / 12.0) };
            let arrival = if settled { 0.0 } else { self.limit.min(self.gap * response).min((1.31 * accel * self.gap).sqrt()) };
            let dv = d * (arrival / self.gap.max(1e-8)) - self.velocity;
            let amount = (1.0 - (-h * if direct { 58.0 } else { 39.0 }).exp()).min(accel * h / dv.len().max(1e-8));
            let old = self.velocity;
            self.velocity = old + dv * amount;
            *center = *center + (old + self.velocity) * (h / 2.0);
            let magnitude = self.velocity.len();
            let tau = 0.15 - 0.11 * smooth((magnitude - 18.0) / 108.0);
            self.bearing = self.bearing + (self.velocity - self.bearing) * (1.0 - (-h / tau).exp());
            self.speed += (magnitude - self.speed) * (1.0 - (-h / 0.055).exp());
            self.peak = self.peak.max(magnitude);
            if self.peak > (0.45 * top).min(228.0) && magnitude < self.peak * 0.54 && self.gap < 0.40 * size && !self.reversing {
                self.braking = true;
                self.last_brake = clock;
                self.peak = 0.0;
            }
            // Once the brake has absorbed the run, don't start a new creep
            // cycle just to cover a leftover point or two.
            let planted = !direct && clock - self.last_brake < 0.45 && self.gap < 2.6 && magnitude < 11.0;
            let quiet = settled || (direct && self.gap < 0.09)
                || (!direct && self.gap < 0.91 && clock - self.last_evidence > 0.27);
            if planted || (magnitude < 3.5 && quiet) {
                self.active = false;
                self.velocity = Point::ZERO;
                self.speed = 0.0;
                self.peak = 0.0;
                self.bearing = Point::ZERO;
            }
        }
        if self.active {
            let b = self.bearing.len();
            let along = self.bearing.x.atan2(-self.bearing.y);
            if self.reversing {
                self.heading = Some((self.goal.x - center.x).atan2(center.y - self.goal.y));
            } else if self.speed < 60.0 && self.gap < 18.0 {
                if self.course.is_some() && now - self.last_evidence < 0.5 { self.heading = self.course }
                else if self.gap > start_gate && b > 0.1 { self.heading = Some(along) }
            } else if b > 2.2 || (b > 0.1 && self.gap > start_gate) {
                self.heading = Some(along);
            }
        }
        // A monitor edge is a physical stop, not a second target offset.
        if center.x < screen.x || center.x > screen.max_x() { self.velocity.x = 0.0 }
        if center.y < screen.y || center.y > screen.max_y() { self.velocity.y = 0.0 }
        *center = screen.clamp(*center);
    }
}
