//! Petting is judged from the pointer's own path in screen space. Body motion
//! can change the zone under the pointer but can never pet the cat by itself.
use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchZone { Forehead, Cheek, Chin, Ears, Back, Belly, Tail, Feet }

#[derive(Clone, Copy, Debug)]
pub struct TouchInput {
    pub zone: Option<TouchZone>,
    pub approaching: bool,
    pub stroking: bool,
    pub rough: bool,
    pub intrusion: bool,
    pub startled: bool,
    pub side: f64,
}
impl Default for TouchInput {
    fn default() -> Self {
        TouchInput { zone: None, approaching: false, stroking: false, rough: false, intrusion: false, startled: false, side: 1.0 }
    }
}

fn near(p: Point, a: Point, b: Point, radius: f64) -> bool {
    let v = b - a;
    let t = unit((p - a).dot(v) / v.dot(v).max(0.000001));
    (p - (a + v * t)).len() < radius
}

/// Projected joints as fractions of the sprite, with positive y pointing up.
#[derive(Clone, Debug)]
pub struct TouchLandmarks([Point; 30]);

impl TouchLandmarks {
    /// Rig samples arrive in a flipped 256-unit square.
    pub fn new(joints: &[V4; 30]) -> Option<Self> {
        let p = joints.map(|j| pt((j[0] as f64 - 128.0) / 256.0, (128.0 - j[1] as f64) / 256.0));
        let usable = p.iter().all(|p| p.finite())
            && ((p[0] - p[26]).len() > 0.01 || (p[0] - p[28]).len() > 0.02);
        usable.then_some(TouchLandmarks(p))
    }

    fn zone(&self, p: Point) -> Option<TouchZone> {
        let j = &self.0;
        if let Some(face) = Self::face(p, j[0], j[26], j[28], j[29]) {
            return Some(face);
        }
        if [13, 17, 21, 25].iter().any(|&i| (p - j[i]).len() < 0.075) {
            return Some(TouchZone::Feet);
        }
        let torso = near(p, j[1], j[2], 0.15);
        if (!torso || p.y < j[1].y.min(j[2].y) - 0.06) && (4..=9).any(|i| near(p, j[i - 1], j[i], 0.066)) {
            return Some(TouchZone::Tail);
        }
        torso.then(|| if p.y < (j[1].y + j[2].y) * 0.5 { TouchZone::Belly } else { TouchZone::Back })
    }

    fn face(p: Point, head: Point, nose: Point, left: Point, right: Point) -> Option<TouchZone> {
        let d = p - head;
        if (p - left).len().min((p - right).len()) < 0.075 {
            return Some(TouchZone::Ears);
        }
        if pt(d.x / 0.19, (d.y - 0.032) / 0.207).len() > 1.0 {
            return None;
        }
        Some(if d.y > 0.052 { TouchZone::Forehead }
            else if p.y < nose.y - 0.028 && d.y < -0.065 { TouchZone::Chin }
            else { TouchZone::Cheek })
    }

    /// The first desktop frame has no rendered landmarks yet.
    fn estimate(p: Point, yaw: f64) -> Option<TouchZone> {
        let s = yaw.sin();
        let head = pt(0.14 * s, 0.045);
        let ear = pt(0.10 * s, 0.255);
        let spread = pt(0.04 + 0.06 * yaw.cos().abs(), 0.0);
        if let Some(face) = Self::face(p, head, head + pt(0.09 * s, -0.04), ear - spread, ear + spread) {
            return Some(face);
        }
        if p.x.abs() < 0.10 + 0.10 * s.abs() && (p.y + 0.26).abs() < 0.066 {
            return Some(TouchZone::Feet);
        }
        let hip = pt(-0.11 * s, -0.085);
        if near(p, pt(s * 0.08, -0.10), hip, 0.16) {
            return Some(if p.y < -0.09 { TouchZone::Belly } else { TouchZone::Back });
        }
        let bend = pt(if s > 0.0 { -0.26 } else { 0.26 }, 0.09);
        (near(p, hip, bend, 0.066) || near(p, bend, bend + pt(0.0, 0.15), 0.066)).then_some(TouchZone::Tail)
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample { point: Point, time: f64 }

const NEVER: f64 = f64::NEG_INFINITY;

#[derive(Clone, Debug)]
pub struct TouchSense {
    last: Option<Sample>,
    approach_anchor: Option<Sample>,
    approach_until: f64,
    last_contact: f64,
    last_motion: f64,
    contact: Option<Sample>,
    away: Option<Sample>,
    rush: Option<Sample>,
    last_surprise: f64,
    pivot: Option<Sample>,
    extreme: Option<Sample>,
    stroke_until: f64,
    rough_until: f64,
    last_turn: f64,
}
impl Default for TouchSense {
    fn default() -> Self {
        TouchSense {
            last: None, approach_anchor: None, approach_until: NEVER, last_contact: NEVER, last_motion: NEVER,
            contact: None, away: None, rush: None, last_surprise: NEVER, pivot: None, extreme: None,
            stroke_until: NEVER, rough_until: NEVER, last_turn: NEVER,
        }
    }
}

impl TouchSense {
    pub fn reset(&mut self) { *self = Self::default() }

    #[allow(clippy::too_many_arguments)]
    pub fn sample(&mut self, now: f64, pointer: Point, center: Point, size: f64, yaw: f64,
                  enabled: bool, resting: bool, landmarks: Option<&TouchLandmarks>) -> TouchInput {
        if !(enabled && now.is_finite() && size.is_finite() && size > 0.0 && yaw.is_finite()
            && pointer.finite() && center.finite()) {
            self.reset();
            return TouchInput::default();
        }
        let cursor = Sample { point: pointer, time: now };
        let local = (pointer - center) * (1.0 / size);
        let radius = local.len();
        let mut input = TouchInput { side: if local.x < 0.0 { -1.0 } else { 1.0 }, ..Default::default() };
        input.zone = match landmarks {
            Some(l) => l.zone(local),
            None => TouchLandmarks::estimate(local, yaw),
        };
        if self.last.is_some_and(|l| now < l.time || now - l.time > 0.25) { self.reset() }
        let last = self.last.replace(cursor);
        let Some(last) = last.filter(|l| now > l.time) else {
            self.approach_anchor = Some(cursor);
            if input.zone.is_some() {
                self.contact = Some(cursor);
                self.pivot = Some(cursor);
                self.extreme = Some(cursor);
            }
            return input;
        };
        let delta = (pointer - last.point) * (1.0 / size);
        let speed = delta.len() / (now - last.time);
        // Slow strokes pause at a reversal. Amplitude, not peak speed,
        // rejects hand tremor in turn().
        if speed > 0.032 { self.last_motion = now }
        let old = (last.point - center) * (1.0 / size);
        let closing = old.len() - radius;
        let touching = input.zone.is_some();

        // Reserve a short pause before contact, inside the companion radius.
        let anchor = self.approach_anchor.unwrap_or(last);
        let travel = (pointer - anchor.point).len() / size;
        let inward = (anchor.point - center).len() / size - radius;
        if closing > 0.0 && inward >= (5.0 / size).max(0.055) && inward > 0.55 * travel
            && radius < (if resting { 0.716 } else { 0.59 }) && speed < 5.5 {
            self.approach_until = now + 0.23;
            self.approach_anchor = Some(cursor);
        } else if now - anchor.time > 0.35 || inward < -0.018 || speed > 5.5 {
            self.approach_anchor = Some(cursor);
            if !touching && inward < -0.018 { self.approach_until = now }
        }
        if radius > 0.76 || closing < -0.06 { self.approach_until = now }

        // A fast pass must finish nearby before it counts as a surprise.
        let front = pt(yaw.sin(), -yaw.cos());
        if speed > 7.5 && closing > 0.55 * delta.len() && old.len() > 0.29
            && old.dot(front) < -0.55 * old.len() && radius < 0.5 && delta.len() < 2.5 {
            self.rush = Some(cursor);
        }
        if let Some(rush) = self.rush {
            if now - rush.time > 0.18 || radius > 0.52 { self.rush = None }
            if touching && now - rush.time >= 0.065 && speed < 2.0 && now - self.last_surprise > 1.2
                && self.rush.is_some() {
                input.startled = true;
                self.last_surprise = now;
                self.rush = None;
            }
        }

        // Rearm a crowding event only on real withdrawal of the cursor.
        if let Some(contact) = self.contact {
            if radius > 0.46 && now - contact.time < 0.65
                && (pointer - contact.point).len() > size * 0.20 && closing < 0.0 {
                self.away = Some(cursor);
                self.contact = None;
            }
        }
        if self.away.is_some_and(|a| now - a.time > 2.2) { self.away = None }
        if touching {
            if self.away.is_some_and(|a| closing > 0.0 && (pointer - a.point).len() > size * 0.17 && now - a.time >= 0.05) {
                input.intrusion = true;
                self.away = None;
            }
            self.last_contact = now;
            self.contact = Some(cursor);
            self.turn(cursor, size);
        }
        // Between the ear tips the fur can briefly leave the face ellipse.
        let grace = if radius < 0.35 { 0.24 } else { 0.10 };
        if now - self.last_contact > grace || now - self.last_motion > 0.18 || radius > 0.48 {
            self.pivot = None;
            self.extreme = None;
            self.stroke_until = now;
            self.rough_until = now;
            self.last_turn = NEVER;
        }
        input.rough = now < self.rough_until;
        input.stroking = !input.rough && now < self.stroke_until;
        input.approaching = now < self.approach_until || input.stroking || input.rough;
        input
    }

    /// Require an out-and-back stroke of meaningful width. Measure each
    /// sweep between turning points rather than summing sensor jitter.
    fn turn(&mut self, cursor: Sample, size: f64) {
        let (Some(pivot), Some(extreme)) = (self.pivot, self.extreme) else {
            self.pivot = Some(cursor);
            self.extreme = Some(cursor);
            return;
        };
        let axis = extreme.point - pivot.point;
        let span = axis.len();
        let width = (0.105 * size).max(7.0);
        let reversed = (extreme.point - cursor.point).dot(axis);
        if span >= width * 0.45 && reversed > span * width * 0.70 {
            // Starting halfway along the forehead gives only half a sweep.
            if span >= width {
                let speed = span / size / (extreme.time - pivot.time).max(0.001);
                if speed > 4.0 || cursor.time - self.last_turn < 0.145 {
                    self.rough_until = cursor.time + 0.32;
                }
                self.stroke_until = cursor.time + 0.45;
                self.last_turn = cursor.time;
            }
            self.pivot = Some(extreme);
            self.extreme = Some(cursor);
        } else if (cursor.point - pivot.point).len() > span {
            self.extreme = Some(cursor);
        }
    }
}
