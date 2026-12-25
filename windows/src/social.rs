//! Mood, memory and social choices. These never replace the locomotion,
//! sleep, hunt or bed clocks in `motion`.
use crate::geom::*;
use crate::pose::{Expression, Pose};
use crate::touch::*;
use std::collections::VecDeque;
use std::f64::consts::PI;

const NEVER: f64 = f64::NEG_INFINITY;

/// Aggregate feelings. These survive a jump between displays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodCarry {
    pub affection: f64,
    pub curiosity: f64,
    pub irritation: f64,
    pub arousal: f64,
    pub comfort: f64,
    pub startle: f64,
    pub space_remaining: f64,
    pub wary: bool,
}
impl Default for MoodCarry {
    fn default() -> Self {
        MoodCarry { affection: 0.60, curiosity: 0.55, irritation: 0.0, arousal: 0.22, comfort: 0.70,
                    startle: 0.0, space_remaining: 0.0, wary: false }
    }
}

/// Stable preferences. The current willingness to be touched lives in `Emotion`.
mod character {
    use crate::touch::TouchZone;
    pub const INDEPENDENCE: f64 = 0.75;
    pub const CURIOSITY: f64 = 0.65;
    pub const SOCIABILITY: f64 = 0.60;
    pub const PLAYFULNESS: f64 = 0.55;
    pub const PATIENCE: f64 = 0.45;
    pub const SENSITIVITY: f64 = 0.25;
    pub const LAZINESS: f64 = 0.70;
    pub fn tolerance(zone: TouchZone, comfort: f64) -> f64 {
        match zone {
            TouchZone::Forehead | TouchZone::Cheek | TouchZone::Chin => 1.0,
            TouchZone::Back => 0.92,
            TouchZone::Ears => 0.74,
            TouchZone::Belly => if comfort > 0.78 { 0.80 } else { 0.45 },
            TouchZone::Tail => 0.32,
            TouchZone::Feet => 0.39,
        }
    }
}

/// Drives live on different time scales. Irritation outlasts contact.
#[derive(Clone, Debug, Default)]
struct Emotion { levels: MoodCarry }

impl Emotion {
    fn settle(&mut self, elapsed: f64, quiet: bool, asleep: bool, playing: bool) {
        let dt = elapsed.max(0.0);
        let approach = |value: f64, target: f64, seconds: f64| value + (target - value) * (1.0 - (-dt / seconds).exp());
        let l = &mut self.levels;
        l.startle *= (-dt / 0.82).exp();
        l.arousal = approach(l.arousal, if asleep { 0.04 } else if playing { 1.0 } else { 0.20 }, if playing { 0.75 } else { 3.0 });
        l.comfort = approach(l.comfort, if asleep { 1.0 } else if quiet { 0.84 } else { 0.55 }, if asleep { 4.0 } else { 14.0 });
        l.affection = approach(l.affection, character::SOCIABILITY, 55.0);
        l.curiosity = approach(l.curiosity, character::CURIOSITY, 12.0);
        if quiet || asleep { l.irritation *= (-dt / if asleep { 2.6 } else { 5.9 }).exp() }
        l.space_remaining = (l.space_remaining - dt).max(0.0);
    }
    fn contact(&mut self, input: &TouchInput, dt: f64, stamina: f64, memory: &SocialMemory) {
        let l = &mut self.levels;
        let liking = character::tolerance(input.zone.unwrap_or(TouchZone::Back), l.comfort);
        let tired = 1.0 + 0.65 * (1.0 - stamina);
        let permission = if memory.invited() { 0.70 } else { 1.0 };
        let disturbance = if memory.interrupted { 1.32 } else { 1.0 };
        let pressure = (if input.rough { 0.37 } else { 0.087 }) * tired * permission * disturbance;
        let repeated = 1.0 + (0.05 * (memory.touch_seconds - 4.0).max(0.0)).min(0.38);
        l.irritation = (l.irritation + dt * pressure * repeated / (liking * (0.55 + character::PATIENCE))).min(1.0);
        let pleasant = !input.rough && liking > 0.65 && l.irritation < 0.52;
        l.affection = unit(l.affection + dt * if pleasant { 0.081 } else { -0.046 });
        l.comfort = unit(l.comfort + dt * if pleasant { 0.115 } else { -0.14 });
        l.arousal = (l.arousal + dt * if input.rough { 0.51 } else { 0.036 }).min(1.0);
    }
    fn surprise(&mut self) {
        self.levels.startle = 0.72 + character::SENSITIVITY;
        self.levels.comfort *= 0.76;
        self.levels.arousal = self.levels.arousal.max(0.74);
    }
    fn separate(&mut self, chased: bool, repeats: usize) {
        let l = &mut self.levels;
        l.wary = true;
        l.space_remaining = (6.0 + 4.0 * character::INDEPENDENCE + if chased { 3.0 } else { 0.0 }
            + 2.0 * repeats.saturating_sub(1).min(8) as f64).min(30.0);
        l.irritation = l.irritation.max(if chased { 0.96 } else { 0.74 });
        l.curiosity *= if chased { 0.42 } else { 0.72 };
        l.comfort *= 0.77;
    }
}

/// Bounded history, in memory only.
#[derive(Clone, Debug)]
struct SocialMemory {
    contacts: VecDeque<(f64, f64)>,
    retreats: Vec<f64>,
    last_contact: f64,
    last_disturbance: f64,
    last_offer: f64,
    approaches: u32,
    interrupted: bool,
    touch_seconds: f64,
}
impl Default for SocialMemory {
    fn default() -> Self {
        SocialMemory { contacts: VecDeque::new(), retreats: Vec::new(), last_contact: NEVER, last_disturbance: NEVER,
                       last_offer: NEVER, approaches: 0, interrupted: false, touch_seconds: 0.0 }
    }
}
impl SocialMemory {
    fn invited(&self) -> bool { self.last_offer.is_finite() && self.last_offer >= self.last_disturbance }
    fn age(&mut self, now: f64) {
        while let Some(&(time, seconds)) = self.contacts.front() {
            if now - time <= 10.0 { break }
            self.touch_seconds = (self.touch_seconds - seconds).max(0.0);
            self.contacts.pop_front();
        }
        self.retreats.retain(|t| now - t <= 60.0);
        if now - self.last_disturbance > 6.0 { self.approaches = 0 }
        if now - self.last_contact > 4.0 { self.interrupted = false }
        if now - self.last_offer > 8.0 { self.last_offer = NEVER }
    }
    fn touch(&mut self, seconds: f64, now: f64, interrupted: bool) {
        self.last_contact = now;
        self.interrupted |= interrupted;
        self.touch_seconds += seconds;
        // Group samples into small bins, independent of the event rate.
        match self.contacts.back_mut() {
            Some(last) if now - last.0 < 0.125 => last.1 += seconds,
            _ => self.contacts.push_back((now, seconds)),
        }
    }
    fn intrusion(&mut self, now: f64) {
        if now - self.last_disturbance > 0.4 { self.approaches += 1 }
        self.last_disturbance = now;
    }
    fn retreat(&mut self, now: f64) {
        self.retreats.push(now);
        self.last_disturbance = now;
        self.last_offer = NEVER;
    }
}

/// Commit to one destination away from the pointer. A diagonal exit is
/// preferable to a head-on path through the cursor.
fn refuge(body: Point, pointer: Point, screen: Rect, size: f64, reach: f64, yaw: f64, avoid: Option<Rect>) -> Point {
    let room = screen.inset((size * 0.55).min(screen.w / 2.0), (size * 0.55).min(screen.h / 2.0));
    let away = if distance(pointer, body) > 1.0 { (body.y - pointer.y).atan2(body.x - pointer.x) } else { yaw + PI / 2.0 };
    let (mut best, mut best_score) = (body, NEVER);
    for i in 0..24 {
        let theta = away + i as f64 * PI / 12.0;
        let p = room.clamp(pt(body.x + theta.cos() * reach, body.y + theta.sin() * reach));
        let d = p - body;
        let path = d.len();
        if path <= 1.0 { continue }
        let clearance = distance(p, pointer);
        let alignment = (body - pointer).dot(d) / path;
        let margin = (room.max_x() - p.x).min(p.x - room.x).min(room.max_y() - p.y).min(p.y - room.y);
        let obstacle = avoid.is_some_and(|a| a.inset(-size / 2.0, -size / 2.0).contains(p));
        let score = 0.58 * clearance + 0.42 * path + 0.72 * alignment + 0.12 * size.min(margin)
            - if obstacle { 3.0 * size } else { 0.0 }
            - if alignment < -0.12 * size { 1.4 * size } else { 0.0 };
        if score > best_score { best_score = score; best = p }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Intent {
    #[default]
    Follow,
    Inspect, Enjoy, Warn, Sidestep, Flee, Alone, Watch, ReturnToOwner,
    Invite, Startle, Play, Lounge, Ignore,
}
impl Intent {
    pub fn traveling(self) -> bool { matches!(self, Intent::Sidestep | Intent::Flee | Intent::ReturnToOwner) }
    pub fn reserved(self) -> bool { matches!(self, Intent::Sidestep | Intent::Flee | Intent::Alone | Intent::Watch) }
    pub fn receptive(self) -> bool { matches!(self, Intent::Inspect | Intent::Enjoy | Intent::Warn | Intent::Invite) }
}

/// One observation for `SocialBrain::step`.
pub struct Scene<'a> {
    pub now: f64,
    pub elapsed: f64,
    pub pointer: Point,
    pub travel: f64,
    pub center: Point,
    pub perch: Option<Point>,
    pub size: f64,
    pub yaw: f64,
    pub screen: Rect,
    pub avoid: Option<Rect>,
    pub landmarks: Option<&'a TouchLandmarks>,
    pub pose: Pose,
    pub stamina: f64,
    pub tired: bool,
    pub engaged: bool,
    pub available: bool,
    pub can_touch: bool,
    pub settled: bool,
    pub input: bool,
    pub can_choose: bool,
    pub click: bool,
}

#[derive(Clone, Debug)]
pub struct SocialBrain {
    emotion: Emotion,
    memory: SocialMemory,
    pub intent: Intent,
    since: f64,
    pub target: Option<Point>,
    pub side: f64,
    pub facing: f64,
    pub zone: Option<TouchZone>,
    pub active_time: f64,
    sense: TouchSense,
    release_at: f64,
    last_approach: f64,
    last_move: f64,
    last_choice: Option<f64>,
    choices: u32,
    crowded: bool,
    last_play: f64,
    chased: bool,
    resumed: bool,
    is_reclining: bool,
    pub rousing: bool,
    last_attention: f64,
    last_turn: f64,
    warned_at: f64,
    anchor: Point,
}
impl Default for SocialBrain {
    fn default() -> Self {
        SocialBrain {
            emotion: Emotion::default(), memory: SocialMemory::default(), intent: Intent::Follow, since: 0.0,
            target: None, side: 1.0, facing: 0.0, zone: None, active_time: 0.0, sense: TouchSense::default(),
            release_at: NEVER, last_approach: NEVER, last_move: NEVER, last_choice: None, choices: 0,
            crowded: false, last_play: NEVER, chased: false, resumed: false, is_reclining: false, rousing: false,
            last_attention: NEVER, last_turn: NEVER, warned_at: NEVER, anchor: Point::ZERO,
        }
    }
}

impl SocialBrain {
    pub fn carry(&self) -> MoodCarry { self.emotion.levels }
    pub fn holds(&self) -> bool { self.intent != Intent::Follow }
    pub fn reclining(&self) -> bool { self.is_reclining && self.intent.receptive() && self.intent != Intent::Warn }

    pub fn restore(&mut self, carried: MoodCarry, elapsed: f64) {
        self.emotion.levels = carried;
        self.emotion.settle(elapsed, true, false, false);
        self.resumed = carried.wary;
    }

    pub fn rest(&mut self, dt: f64, asleep: bool) {
        self.sense.reset();
        self.is_reclining = false;
        self.rousing = false;
        self.active_time = 0.0;
        self.last_choice = None;
        self.warned_at = NEVER;
        self.intent = Intent::Follow;
        self.target = None;
        self.zone = None;
        self.resumed = false;
        self.emotion.levels.wary = false;
        self.emotion.levels.space_remaining = 0.0;
        self.emotion.settle(dt, true, asleep, false);
        if asleep { self.memory = SocialMemory::default() }
    }

    fn choose(&mut self, next: Intent, now: f64, point: Point) { self.go(next, now, point, None) }

    fn go(&mut self, next: Intent, now: f64, point: Point, goal: Option<Point>) {
        let prior = self.intent;
        self.intent = next;
        self.since = now;
        self.active_time = 0.0;
        if next != Intent::Inspect { self.rousing = false }
        self.target = goal;
        self.anchor = point;
        let departs = next == Intent::Follow || next.traveling() || next == Intent::Alone;
        if departs { self.zone = None }
        if next == Intent::Lounge { self.is_reclining = true }
        if departs || next == Intent::Invite { self.is_reclining = false }
        if next == Intent::Follow {
            // Keep the contact sample until its re-entry window expires.
            if !prior.receptive() { self.sense.reset() }
            self.emotion.levels.wary = false;
            self.emotion.levels.space_remaining = 0.0;
        }
        if next == Intent::Invite {
            self.memory.last_offer = now;
            self.last_choice = Some(now);
        }
        if next == Intent::Alone { self.crowded = false; self.last_turn = now }
    }

    /// Perception precedes target selection. An ordinary swipe is allowed
    /// to pass without any pressure or lasting consequence.
    pub fn step(&mut self, s: Scene) {
        let (now, pointer, center, size) = (s.now, s.pointer, s.center, s.size);
        let dt = bound(s.elapsed, 0.0, 0.10);
        if self.last_choice.is_none() { self.last_choice = Some(now); self.since = now }
        self.memory.age(now);
        let d = distance(pointer, center) / size;
        let sleeping = matches!(s.pose, Pose::Sleep | Pose::Lie);
        if s.travel > (dt * size * 0.10).max(0.01) { self.last_move = now }
        self.active_time = (now - self.since).max(0.0);
        let contact_allowed = s.available && s.can_touch && !s.input && s.elapsed <= 0.28;
        let touch = self.sense.sample(now, pointer, center, size, s.yaw, contact_allowed, s.settled || self.holds(), s.landmarks);
        let stroking = touch.stroking || touch.rough;
        let quiet = !stroking && now - self.memory.last_contact > 0.34;
        self.emotion.settle(s.elapsed, quiet, sleeping, s.engaged);
        if self.resumed && s.available {
            self.resumed = false;
            self.choose(Intent::Alone, now, pointer);
            self.facing = s.yaw;
        }
        if !s.available {
            if self.intent.reserved() { self.resumed = true }
            else if self.holds() { self.choose(Intent::Follow, now, pointer) }
            return;
        }
        let exhausted = s.tired || s.stamina <= 0.23;
        let from = distance(pointer, self.anchor) / size;
        let toward = if pointer.x < center.x { -1.0 } else { 1.0 };
        if s.click && self.intent == Intent::Follow && s.settled && !sleeping && !s.engaged
            && (self.carry().irritation > 0.43 || (exhausted && self.carry().comfort > 0.81)) {
            self.facing = s.yaw;
            self.side = toward;
            self.choose(Intent::Ignore, now, pointer);
            return;
        }
        if s.input && !self.intent.reserved() && self.intent != Intent::Ignore {
            if self.holds() { self.choose(Intent::Follow, now, pointer) }
            return;
        }
        if touch.approaching { self.last_approach = now }
        if touch.intrusion { self.memory.intrusion(now) }

        if self.intent.reserved() {
            // A renewed approach must be made by the pointer. Walking past a
            // parked cursor cannot cause a second flight.
            if d > 0.76 { self.crowded = true }
            if self.crowded && d < 0.52 && from > 0.46 && now - self.last_move < 0.12
                && (touch.approaching || touch.zone.is_some()) && contact_allowed {
                self.chased = true;
            }
            if self.intent.traveling() {
                if self.intent == Intent::Flee && self.active_time < 0.40 { self.chased = false }
                if self.target.is_some_and(|t| distance(center, t) < 0.7 || self.active_time > 8.0) {
                    self.choose(Intent::Alone, now, pointer);
                    self.facing = if center.x > pointer.x { 1.23 } else { -1.23 };
                }
                return;
            }
            if self.chased && now - self.last_turn > 0.26 {
                self.chased = false;
                self.leave(&s, !exhausted, true);
                return;
            }
            if self.intent == Intent::Alone {
                if self.carry().space_remaining <= 0.0 && self.carry().irritation < 0.33 {
                    self.choose(Intent::Watch, now, pointer);
                }
                return;
            }
            if self.active_time > 1.22 {
                // Stop at the owner's side. A moving pointer cannot keep
                // dragging the end point of this walk around the screen.
                let inclined = now - self.last_move > 0.48 && !exhausted
                    && self.carry().affection + self.carry().curiosity > 0.75 && d < 9.0 && d > 0.95;
                if let Some(perch) = s.perch.filter(|_| inclined) {
                    let reach = perch * 0.78 + pointer * 0.22;
                    let safe = s.screen.inset(size / 2.0, size / 2.0).contains(reach)
                        && !s.avoid.is_some_and(|a| a.inset(-size / 2.0, -size / 2.0).contains(reach));
                    self.go(Intent::ReturnToOwner, now, pointer, Some(if safe { reach } else { perch }));
                } else if self.active_time > 3.2 {
                    self.last_choice = Some(now);
                    self.choose(Intent::Follow, now, pointer);
                }
            }
            return;
        }
        match self.intent {
            Intent::ReturnToOwner => {
                if from > 0.9 || self.active_time > 16.0 {
                    self.last_choice = Some(now);
                    self.choose(Intent::Follow, now, pointer);
                } else if self.target.is_some_and(|t| distance(center, t) < 0.7) {
                    self.emotion.levels.wary = false;
                    self.side = toward;
                    self.facing = self.side * 0.36;
                    self.choose(Intent::Invite, now, pointer);
                }
                return;
            }
            Intent::Startle => {
                if self.active_time > 0.54 {
                    if stroking || touch.intrusion { self.leave(&s, false, false) }
                    else { self.choose(Intent::Follow, now, pointer) }
                }
                return;
            }
            Intent::Play | Intent::Ignore => {
                if from > 0.95 || self.active_time > if self.intent == Intent::Play { 1.32 } else { 0.82 } {
                    self.choose(Intent::Follow, now, pointer);
                }
                return;
            }
            _ => {}
        }
        if !contact_allowed {
            if self.holds() { self.choose(Intent::Follow, now, pointer) }
            return;
        }
        if touch.startled && s.settled && (!self.intent.receptive() || self.intent == Intent::Inspect) && !sleeping {
            self.emotion.surprise();
            self.side = touch.side;
            self.facing = s.yaw;
            self.choose(Intent::Startle, now, pointer);
            return;
        }
        if self.intent == Intent::Lounge && (from > 0.75 || self.active_time > 3.1) {
            self.choose(Intent::Follow, now, pointer);
        }
        if matches!(self.intent, Intent::Follow | Intent::Lounge) && s.settled && (touch.approaching || touch.intrusion) {
            if s.pose == Pose::Groom || sleeping { self.last_attention = now }
            self.rousing = sleeping;
            self.side = touch.side;
            if !self.is_reclining { self.facing = bound(s.yaw, -0.38, 0.38) }
            self.release_at = now + 0.36;
            self.choose(Intent::Inspect, now, pointer);
        }
        if self.intent.receptive() || self.intent == Intent::Lounge {
            if let Some(hit) = touch.zone {
                self.zone = Some(hit);
                if s.travel > (0.08 * size * dt).max(0.02) && (now - self.last_approach < 0.9 || d < 0.38) {
                    self.release_at = self.release_at.max(now + 0.42);
                }
            }
            if stroking {
                let mut stroke = touch;
                stroke.zone = stroke.zone.or(self.zone);
                if self.is_reclining && matches!(self.zone, Some(TouchZone::Belly | TouchZone::Back)) {
                    stroke.zone = Some(TouchZone::Belly);
                    self.zone = stroke.zone;
                }
                let interrupted = s.pose == Pose::Groom || sleeping || now - self.last_attention < 1.8;
                self.memory.touch(dt, now, interrupted);
                self.emotion.contact(&stroke, dt, s.stamina, &self.memory);
                self.release_at = now + 0.68;
                if !matches!(self.intent, Intent::Warn | Intent::Enjoy) { self.choose(Intent::Enjoy, now, pointer) }
            }
            if touch.intrusion && self.memory.approaches > 1 {
                self.emotion.levels.irritation = (self.carry().irritation + 0.21).min(1.0);
                self.release_at = now + 0.68;
            }
            if self.intent != Intent::Warn && self.carry().irritation >= 0.55 && (stroking || touch.intrusion) {
                if now - self.warned_at > 4.0 { self.warned_at = now }
                self.choose(Intent::Warn, now, pointer);
                self.release_at = now + 0.94;
            }
            // Repeated withdrawals must not restart the entire warning.
            if self.intent == Intent::Warn && now - self.warned_at > 0.82
                && (stroking || touch.intrusion) && self.carry().irritation > 0.78 {
                self.leave(&s, false, false);
                return;
            }
            if self.intent == Intent::Invite {
                if self.active_time > 2.9 || d > 1.30 { self.choose(Intent::Follow, now, pointer) }
            } else if self.intent != Intent::Lounge && !stroking
                && (d > 0.91 || now > self.release_at.max(self.last_approach + 0.24)) {
                self.choose(Intent::Follow, now, pointer);
            }
            return;
        }
        if s.pose == Pose::Groom || sleeping { self.last_attention = now }
        if !(s.can_choose && s.settled && !sleeping && s.pose != Pose::Groom && !exhausted
            && now - self.last_move > 0.56 && d > 0.52 && d < 1.20) { return }
        // Variations are deterministic so a trace replays at any refresh rate.
        let mood = self.carry();
        if mood.arousal > 0.71 - 0.20 * character::PLAYFULNESS && s.stamina > 0.65
            && now - self.last_play > 34.0 && now - self.memory.last_contact > 6.0 {
            self.last_play = now;
            self.facing = s.yaw;
            self.side = touch.side;
            self.choose(Intent::Play, now, pointer);
        } else if now - self.last_choice.unwrap_or(now) > 31.0 + 11.0 * character::INDEPENDENCE && mood.irritation < 0.20 {
            self.last_choice = Some(now);
            self.choices += 1;
            self.side = touch.side;
            self.facing = self.side * 0.54;
            let seek = mood.affection + 0.52 * mood.curiosity + 0.12 * (self.choices as f64 * 2.9).cos();
            let rest = character::LAZINESS * mood.comfort + 0.26;
            self.choose(if seek >= rest { Intent::Invite } else { Intent::Lounge }, now, pointer);
        }
    }

    fn leave(&mut self, s: &Scene, fast: bool, chased: bool) {
        let reach = s.size * if fast { 4.25 + self.carry().arousal.min(1.0) } else { 1.94 };
        let goal = refuge(s.center, s.pointer, s.screen, s.size, reach, s.yaw, s.avoid);
        self.memory.retreat(s.now);
        self.emotion.separate(chased, self.memory.retreats.len());
        self.chased = false;
        self.crowded = false;
        self.warned_at = NEVER;
        self.go(if fast { Intent::Flee } else { Intent::Sidestep }, s.now, s.pointer, Some(goal));
    }

    /// Layer eyelids, chin, lean, paw, ear, tail and torso on the current pose.
    pub fn expression(&self, yaw: f64) -> Expression {
        let t = self.active_time;
        let side = self.side as f32;
        let paw: f32 = if yaw.sin().abs() > 0.44 { if yaw.sin() < 0.0 { 1.0 } else { -1.0 } } else { side };
        let ease = |t: f64| smooth(t) as f32;
        let beat = |delay: f64, length: f64| ease((t - delay) / (0.30 * length)) * ease((delay + length - t) / (0.42 * length));
        let sway = (t * 4.25).sin() as f32;
        let flick = (t * 11.3).sin() as f32;
        let mut e = Expression::default();
        match self.intent {
            Intent::Inspect => {
                e.face[1] = 0.24 * side;
                e.detail[0] = side * beat(0.0, 0.35);
            }
            Intent::Enjoy | Intent::Invite => {
                let rub = 0.65 + 0.34 * sway;
                e.face[0] = 0.48 + 0.52 * ease(0.48 + 0.56 * (4.25 * t - 0.75).sin());
                e.face[1] = side * rub;
                e.face[2] = if self.zone == Some(TouchZone::Chin) { 0.98 } else { 0.26 + 0.22 * rub };
                e.face[3] = if self.intent == Intent::Invite || self.zone == Some(TouchZone::Cheek) { rub } else { 0.42 * rub };
                if self.zone == Some(TouchZone::Back) { e.body[2] = 0.65 + 0.24 * sway }
                if self.zone == Some(TouchZone::Ears) { e.detail[0] = side * flick.max(0.0) }
                e.body[3] = 0.26 * (t * 2.6).sin() as f32;
            }
            Intent::Warn => {
                e.body[0] = 0.58 + 0.34 * ease(t - 0.2);
                e.body[3] = flick;
                e.detail[0] = side * (-flick).max(0.0);
                e.detail[2] = -side * (0.60 + 0.24 * sway);
                e.detail[1] = paw * beat(0.38, 0.68);
            }
            Intent::Startle => {
                e.body[1] = beat(0.0, 0.49);
                e.body[0] = 0.61;
                e.detail[0] = -side * beat(0.07, 0.35);
            }
            Intent::Flee | Intent::Sidestep => {
                e.body[3] = beat(0.0, 0.55) * flick;
                e.body[0] = 0.74 * beat(0.0, 0.82);
            }
            Intent::Alone => {
                e.body[3] = 0.68 * (t * 5.4).sin() as f32 * ease(1.0 - t / 3.0);
                e.detail[0] = side * (beat(0.2, 0.32) + beat(1.56, 0.44) + beat(6.4, 0.45));
                e.face[0] = beat(0.8, 0.69) + beat(6.7, 0.54);
            }
            Intent::Watch => {
                e.detail[0] = side * beat(0.22, 0.45);
                e.face[2] = 0.19;
            }
            Intent::Ignore => {
                e.detail[0] = -side * beat(0.03, 0.26);
                e.detail[2] = -side * beat(0.09, 0.7);
                e.face[0] = beat(0.12, 0.6);
            }
            Intent::Lounge => {
                e.detail[3] = ease((t - 0.3) / 0.58) * ease((3.0 - t) / 0.72);
                e.face[0] = 0.74 * e.detail[3];
                e.body[3] = 0.36 * sway;
            }
            Intent::Play => {
                e.body[3] = 0.74 * flick;
                e.detail[1] = paw * beat(0.77, 0.42);
            }
            Intent::ReturnToOwner | Intent::Follow => {}
        }
        if self.reclining() { e.detail[3] = 1.0 }
        e
    }
}
