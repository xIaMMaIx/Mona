//! One cat's movement, attention, stamina and input history. No system calls:
//! an input trace replays identically on any machine and at any frame rate.
mod gesture;
mod pursuit;

use crate::crossing::EdgeFrame;
use crate::geom::*;
use crate::pose::*;
use crate::social::*;
use crate::touch::TouchLandmarks;
use gesture::*;
use pursuit::*;
use std::f64::consts::PI;

/// Automatic counts grooming separately from the idle-to-nap delay.
/// Positive values are fixed deadlines. Zero disables idle naps.
pub const AUTOMATIC_NAP: f64 = -1.0;
const USUAL_NAP: f64 = 4.3;
const WALK_LENGTH: f64 = 1.16;

/// Points per second. A double-size cat takes longer strides without
/// doubling its speed.
pub fn max_speed(size: f64) -> f64 { bound(600.0 * (size.max(1.0) / 78.0).sqrt(), 360.0, 1050.0) }
pub fn max_acceleration(size: f64) -> f64 { max_speed(size) * 5.0 }

/// Only durable physical and emotional state crosses displays.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    pub stamina: f64,
    pub attention: f64,
    pub phase: f64,
    pub exhausted: bool,
    pub mood: MoodCarry,
}

/// Bed rest is separate from a nap. Only a recall releases it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Den { Away, Returning, Settling, Asleep, Emerging }
impl Den {
    pub fn occupied(self) -> bool { matches!(self, Den::Settling | Den::Asleep | Den::Emerging) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Resting, Locomotion, Interaction, Circling, Dizzy, Recovering, Sleeping, Waking, Fatigued }

#[derive(Clone, Copy, Debug)]
pub struct Snapshot {
    pub state: State,
    pub den: Den,
    pub trick: Trick,
    pub hunt: Hunt,
    pub last_seen: Option<Point>,
    pub entered_at: f64,
    pub position: Point,
    pub velocity: Point,
    pub yaw: f64,
    pub spin: f64,
    pub stamina: f64,
    pub attention: f64,
    pub confusion: f64,
    pub cooldown: f64,
    pub step_phase: f64,
    pub turn_phase: f64,
    pub exhausted: bool,
    pub locked: bool,
    pub pose: Pose,
    pub intent: Intent,
}

/// One observation per frame.
pub struct Input<'a> {
    pub now: f64,
    pub mouse: Point,
    pub screen: Rect,
    pub size: f64,
    /// Bit 0 left, bit 1 right, bit 2 middle.
    pub buttons: u32,
    pub nap_after: f64,
    pub center_target: Option<Point>,
    pub companion_target: Option<Point>,
    pub interest: Interest,
    pub bed: Option<Point>,
    pub auto_rest: bool,
    pub allow_idle_wash: bool,
    pub landmarks: Option<&'a TouchLandmarks>,
    pub avoid: Option<Rect>,
    pub social: bool,
}
impl Default for Input<'_> {
    fn default() -> Self {
        Input { now: 0.0, mouse: Point::ZERO, screen: Rect::default(), size: 78.0, buttons: 0, nap_after: AUTOMATIC_NAP,
                center_target: None, companion_target: None, interest: Interest::Plain, bed: None, auto_rest: true,
                allow_idle_wash: true, landmarks: None, avoid: None, social: true }
    }
}

/// Each excerpt begins and ends near a seated pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wash { Full, RightEar, Coat, LeftEar }
impl Wash {
    const ALL: [Wash; 4] = [Wash::Full, Wash::RightEar, Wash::Coat, Wash::LeftEar];
    fn range(self) -> (f64, f64) {
        match self {
            Wash::Full => (0.0, 9.6),
            Wash::RightEar => (2.24, 3.96),
            Wash::Coat => (5.94, 9.6),
            Wash::LeftEar => (4.01, 5.93),
        }
    }
    fn duration(self) -> f64 { self.range().1 - self.range().0 }
}

/// One outcome per frame. A missing clock uses distance (gaits) or the time
/// since entry (other clips).
struct Transition { state: State, pose: Pose, clock: Option<f64>, wash: Option<Wash> }
impl Transition {
    fn new(state: State, pose: Pose) -> Self { Transition { state, pose, clock: None, wash: None } }
    fn at(state: State, pose: Pose, clock: f64) -> Self { Transition { state, pose, clock: Some(clock), wash: None } }
    fn wash(section: Wash, elapsed: f64) -> Self {
        Transition { state: State::Resting, pose: Pose::Groom, clock: Some(section.range().0 + elapsed), wash: Some(section) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Wake { start: f64, origin: Point, quick: bool, offset: f64 }
#[derive(Clone, Copy, Debug)]
struct Reaction { pose: Pose, start: f64, at: Point, radius: f64 }
#[derive(Clone, Copy, Debug)]
struct Cue { pose: Pose, start: f64, end: f64 }
#[derive(Clone, Copy, Debug)]
struct Paw { pose: Pose, start: f64, length: f64 }
#[derive(Clone, Debug)]
struct Blend { source: Vec<PoseSample>, start: f64, duration: f64 }

#[derive(Clone, Debug)]
pub struct Motion {
    sight: Sight,
    click_point: Option<(Point, f64)>,
    den: Den,
    den_since: f64,
    weary_return: bool,
    rest_requested: bool,
    recall_requested: bool,
    rest_armed: bool,
    social: SocialBrain,
    state: State,
    entered_at: f64,
    stamina: f64,
    exhausted: bool,
    attention: f64,
    body_velocity: Point,
    recovery_end: f64,
    frame: Option<(f64, Point, Rect)>,
    center: Point,
    prefer_left: bool,
    pursuit: Pursuit,
    notice: Notice,
    gaze: V3,
    home_yaw: Option<f64>,
    velocity: Point,
    heading: f64,
    yaw: f64,
    spin: f64,
    bank: f64,
    turn_side: f64,
    last_travel: f64,
    pivot: f64,
    brake: f64,
    phase: f64,
    turn_phase: f64,
    stride_scale: f64,
    lift: f64,
    activity: f64,
    wash: Option<Wash>,
    wash_yaw: f64,
    wash_index: usize,
    groom_ready: f64,
    anchor: Point,
    wake: Option<Wake>,
    rhythm: Rhythm,
    requested_trick: Option<Trick>,
    held: u32,
    quiet_press: bool,
    dragged_this_press: bool,
    drag_origin: Option<Point>,
    dragging: bool,
    paw: Option<Paw>,
    taps: Vec<Pose>,
    last_press: Option<(Pose, f64)>,
    cue: Option<Cue>,
    wheel: Wheel,
    shake: Shake,
    orbit: Orbit,
    spin_sign: f64,
    confusion: f64,
    reaction: Option<Reaction>,
    cooldown: f64,
    away_since: Option<f64>,
    current: Moment,
    began: f64,
    transition: Option<Blend>,
}

impl Default for Motion {
    fn default() -> Self {
        Motion {
            sight: Sight::default(), click_point: None, den: Den::Away, den_since: 0.0, weary_return: false,
            rest_requested: false, recall_requested: false, rest_armed: true, social: SocialBrain::default(),
            state: State::Resting, entered_at: 0.0, stamina: 1.0, exhausted: false, attention: 1.0,
            body_velocity: Point::ZERO, recovery_end: -100.0, frame: None, center: Point::ZERO, prefer_left: false,
            pursuit: Pursuit::default(), notice: Notice::default(), gaze: V3::ZERO, home_yaw: None,
            velocity: Point::ZERO, heading: -0.68, yaw: -0.68, spin: 0.0, bank: 0.0, turn_side: 0.0,
            last_travel: -100.0, pivot: -100.0, brake: -100.0, phase: 0.0, turn_phase: 0.0, stride_scale: 1.0,
            lift: 0.0, activity: 0.0, wash: None, wash_yaw: Pose::GROOM_YAW, wash_index: 0,
            groom_ready: f64::NEG_INFINITY, anchor: Point::ZERO, wake: None, rhythm: Rhythm::default(),
            requested_trick: None, held: 0, quiet_press: false, dragged_this_press: false, drag_origin: None,
            dragging: false, paw: None, taps: Vec::new(), last_press: None, cue: None, wheel: Wheel::default(),
            shake: Shake::default(), orbit: Orbit::default(), spin_sign: 1.0, confusion: 0.0, reaction: None,
            cooldown: -100.0, away_since: None, current: Moment::new(Pose::Idle, 0.0, -0.68), began: 0.0, transition: None,
        }
    }
}

impl Motion {
    pub fn carry(&self) -> Carry {
        Carry { stamina: self.stamina, attention: self.attention, phase: self.phase, exhausted: self.exhausted, mood: self.social.carry() }
    }
    pub fn moment(&self) -> &Moment { &self.current }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            state: self.state, den: self.den, trick: self.rhythm.active, hunt: self.sight.phase,
            last_seen: self.sight.last_seen, entered_at: self.entered_at, position: self.center,
            velocity: self.body_velocity, yaw: self.yaw, spin: self.spin, stamina: self.stamina,
            attention: self.attention, confusion: self.confusion,
            cooldown: (self.cooldown - self.frame.map_or(0.0, |f| f.0)).max(0.0),
            step_phase: self.phase, turn_phase: self.turn_phase, exhausted: self.exhausted,
            locked: matches!(self.state, State::Dizzy | State::Circling) || self.reacting(Pose::Purr),
            pose: self.current.pose, intent: self.social.intent,
        }
    }

    fn reacting(&self, pose: Pose) -> bool { self.reaction.is_some_and(|r| r.pose == pose) }
    fn cued(&self, pose: Pose) -> bool { self.cue.is_some_and(|c| c.pose == pose) }

    fn adopt(&mut self, value: Carry) {
        *self = Motion::default();
        self.stamina = value.stamina;
        self.attention = value.attention;
        self.phase = value.phase;
        self.exhausted = value.stamina <= 0.18 || (value.exhausted && value.stamina < 0.47);
        self.rest_armed = !self.exhausted;
    }

    /// Run a display crossing instead of ordinary pursuit. Seed pursuit at
    /// the current point, so a landing or an aborted run has no snap.
    pub fn cross(&mut self, sample: EdgeFrame, now: f64, mouse: Point, screen: Rect, size: f64) -> Point {
        let old = self.center;
        let delta = self.frame.filter(|f| f.2 == screen).map_or(0.0, |f| now - f.0);
        self.adopt(sample.carry);
        self.social.restore(sample.carry.mood, bound(delta, 0.0, 0.1));
        let pose = sample.moment;
        self.center = sample.center;
        self.yaw = pose.yaw;
        self.heading = pose.yaw;
        self.activity = now;
        self.began = now - pose.time;
        self.anchor = mouse;
        self.frame = Some((now, mouse, screen));
        self.sight.reset(mouse, now);
        self.orbit.suppress(mouse, now);
        self.enter(if pose.pose.is_gait() { State::Locomotion } else { State::Interaction }, now);
        self.current = pose;
        if delta > 0.0 && delta <= 0.2 { self.body_velocity = (self.center - old) * (1.0 / delta) }
        self.chase(Chase { snap: true, exact: true, ..self.stand_still(sample.center, screen.room(size), now, size) });
        // The edge renderer clips exactly at the physical display boundary.
        self.center = sample.center;
        self.center
    }

    fn stand_still(&self, target: Point, screen: Rect, now: f64, size: f64) -> Chase {
        Chase { target, lock: None, screen, now, dt: 0.0, size, snap: false, reset_history: true, stamina: self.stamina,
                tired: self.exhausted, attention: self.attention, hold: false, exact: true }
    }
    fn chase(&mut self, c: Chase) { self.pursuit.step(&mut self.center, &c) }

    /// Capture clicks that begin and end between frames.
    pub fn click(&mut self, point: Point, now: f64) {
        if self.den != Den::Away || !point.finite() || self.reacting(Pose::Dizzy) { return }
        self.rhythm.tap(Pose::Left, Some(point), now);
        self.click_point = Some((point, now));
    }
    pub fn rest(&mut self) { self.rest_requested = true; self.recall_requested = false }
    pub fn recall(&mut self) { self.recall_requested = true; self.rest_requested = false }

    #[allow(clippy::too_many_arguments)]
    fn visit_bed(&mut self, bed: Point, now: f64, mouse: Point, screen: Rect, size: f64, dt: f64, elapsed: f64,
                 snap: bool, automatic: bool) -> bool {
        if self.stamina >= 0.47 { self.rest_armed = true }
        if std::mem::take(&mut self.recall_requested) {
            // Do not send her straight back until she has recovered and
            // tired again.
            if self.exhausted { self.rest_armed = false }
            if self.den == Den::Returning { self.den = Den::Away }
            else if matches!(self.den, Den::Asleep | Den::Settling) {
                self.den = Den::Emerging;
                self.den_since = now;
            }
        }
        let tired = automatic && self.rest_armed && self.exhausted && self.reaction.is_none() && self.orbit.center.is_none()
            && self.sight.phase != Hunt::Pouncing && self.held == 0 && !self.quiet_press && self.cue.is_none()
            && self.wake.is_none() && now >= self.recovery_end;
        if (self.den == Den::Away && (tired || self.rest_requested)) || (self.rest_requested && self.den == Den::Emerging) {
            self.rest_armed = false;
            self.den = Den::Returning;
            self.weary_return = self.exhausted;
            self.pursuit = Pursuit::default();
            self.lift = 0.0;
            self.wash = None;
            self.den_since = now;
            self.reaction = None;
            self.wake = None;
            self.cue = None;
            self.paw = None;
            self.click_point = None;
            self.taps.clear();
            self.drag_origin = None;
            self.dragging = false;
            self.quiet_press = false;
            self.held = 0;
            self.shake = Shake::default();
            self.orbit.clear();
            self.wheel = Wheel::default();
            self.notice = Notice::default();
            self.sight.reset(mouse, now);
            self.rhythm.clear();
            self.requested_trick = None;
            self.pivot = -100.0;
            self.brake = -100.0;
            self.recovery_end = -100.0;
            self.confusion = 0.0;
            self.gaze = V3::ZERO;
        }
        if self.den == Den::Away { return false }
        self.rest_requested = false;
        self.anchor = mouse;
        self.activity = now;
        self.velocity = Point::ZERO;
        if self.den == Den::Emerging && now - self.den_since >= 1.12 {
            self.den = Den::Away;
            self.sight.reset(mouse, now);
            self.orbit.suppress(mouse, now);
            return false;
        }
        let previous = self.center;
        // Clamp the way pursue() clamps a live target, so a large cat on a
        // narrow display can still reach its bed.
        let goal = screen.room(size).clamp(bed);
        if self.den == Den::Returning && !snap {
            self.pursuit.walk_home(&mut self.center, goal, size, self.weary_return, now - self.den_since, dt);
            if let Some(h) = self.pursuit.heading { self.heading = h }
            self.last_travel = now;
        } else { self.center = goal }
        self.body_velocity = if snap || elapsed <= 0.0 { Point::ZERO } else { (self.center - previous) * (1.0 / elapsed) };
        if self.den == Den::Returning && (snap || !self.pursuit.active) { self.den = Den::Settling; self.den_since = now }
        if self.den == Den::Settling && now - self.den_since >= 1.20 { self.den = Den::Asleep; self.den_since = now }
        let age = now - self.den_since;
        let facing = if goal.x > screen.mid_x() { -0.45 } else { 0.45 };
        self.home_yaw = Some(facing);
        let (pose, clock) = match self.den {
            Den::Returning => {
                self.enter(if self.exhausted { State::Fatigued } else { State::Locomotion }, now);
                // Keep each planted paw fixed to the ground even in the last
                // half step. Use the walking stride, never the chase clock.
                let pace = self.pursuit.speed / self.pursuit.limit.max(1.0);
                self.stride_scale = 0.80 + if self.weary_return { 0.20 } else { 0.35 } * pace;
                let stride = size * WALK_LENGTH / 3.86 * self.stride_scale;
                self.phase = (self.phase + distance(previous, self.center) / stride) % 1.0;
                (Pose::Walk, self.phase * Pose::Walk.seconds())
            }
            Den::Settling => { self.enter(State::Resting, now); (Pose::Lie, unit(age / 1.20) * Pose::Lie.seconds()) }
            Den::Asleep => { self.enter(State::Sleeping, now); (Pose::Sleep, age) }
            Den::Emerging => { self.enter(State::Waking, now); (Pose::Wake, unit(age / 1.12) * Pose::Wake.seconds()) }
            Den::Away => return false,
        };
        if self.den.occupied() { self.lift = 0.0; self.stride_scale = 1.0 }
        self.orient(goal, now, dt, pose, snap, self.den.occupied().then_some(facing));
        self.current = self.present(pose, Some(clock), now, snap);
        if self.den == Den::Returning { self.current.gaze[1] = if self.weary_return { -0.17 } else { -0.08 } }
        true
    }

    fn energy(&mut self, elapsed: f64) {
        // Charge for the behaviour actually played in the previous interval.
        let per_second = match self.state {
            State::Sleeping => if self.den == Den::Asleep { 0.10 } else { 0.35 },
            State::Resting => if self.den == Den::Settling { 0.055 } else { 0.20 },
            State::Dizzy => 0.04,
            State::Recovering | State::Waking => 0.10,
            State::Circling => -0.09,
            State::Fatigued => 0.028,
            State::Interaction => match self.rhythm.active {
                Trick::Dance | Trick::Bounce | Trick::Flop => -0.074,
                Trick::CatchAir | Trick::Hug => -0.032,
                Trick::Knead | Trick::Peek => 0.05,
                Trick::None => 0.025,
            },
            State::Locomotion => match self.current.pose {
                Pose::Sprint => -0.135,
                Pose::Run => -0.058,
                Pose::Trot | Pose::Pivot => -0.026,
                _ => 0.018,
            },
        };
        // A suspended machine is time off the chase.
        let active = if elapsed > 0.30 { 0.10 } else { elapsed };
        self.stamina = unit(self.stamina + active * per_second + (elapsed - active) * 0.20);
        if self.stamina <= 0.18 { self.exhausted = true }
        if self.stamina >= 0.47 { self.exhausted = false }
    }

    fn enter(&mut self, next: State, now: f64) {
        if self.state == next { return }
        match self.state {
            State::Waking => self.wake = None,
            // An unfinished, interrupted loop must be immediately retryable.
            State::Circling => if next == State::Dizzy { self.orbit.pause(now) } else { self.orbit.clear() },
            State::Recovering => self.recovery_end = -100.0,
            _ => {}
        }
        self.state = next;
        self.entered_at = now;
        match next {
            State::Dizzy | State::Circling => {
                self.brake = -100.0;
                self.pivot = -100.0;
                self.paw = None;
                self.taps.clear();
                self.wheel = Wheel::default();
            }
            State::Sleeping => {
                self.shake = Shake::default();
                self.orbit.clear();
                self.velocity = Point::ZERO;
            }
            State::Recovering => self.wake = None,
            _ => {}
        }
    }

    /// An explicit demonstration does not manufacture mouse events.
    pub fn perform(&mut self, trick: Trick, now: f64) {
        if self.den != Den::Away || self.reaction.is_some() || trick == Trick::None { return }
        self.requested_trick = Some(trick);
        self.activity = now;
    }

    /// Signed scroll distance, in points. Several deltas may arrive between frames.
    pub fn scroll(&mut self, delta: Point, now: f64) {
        if self.den != Den::Away || !delta.finite() || delta.x.abs().max(delta.y.abs()) <= 0.01 || self.reacting(Pose::Dizzy) { return }
        self.wheel.add(delta, now, self.current.pose);
    }

    pub fn trigger(&mut self, pose: Pose, now: f64, duration: f64, pointer: Option<Point>) {
        if self.den != Den::Away || self.reacting(Pose::Dizzy) { return }
        if pose.paw() {
            self.press(pose, now, duration, true);
        } else {
            self.rhythm.clear();
            self.paw = None;
            self.taps.clear();
            self.wheel = Wheel::default();
            self.wake = None;
            if pose == Pose::Dizzy {
                self.cue = None;
                self.spin_sign = if self.yaw.sin() < 0.0 { -1.0 } else { 1.0 };
                self.reaction = Some(Reaction { pose, start: now, at: self.center, radius: 40.0 });
                self.away_since = None;
                self.orbit.pause(now);
            } else {
                self.reaction = None;
                if pose == Pose::Groom {
                    // Selecting a menu item can move the pointer and queue a
                    // click between ticks. Only subsequent input cancels.
                    self.click_point = None;
                    self.anchor = pointer.or(self.frame.map(|f| f.1)).unwrap_or(self.anchor);
                }
                self.cue = Some(Cue { pose, start: now, end: now + duration.max(0.0) });
            }
        }
        self.activity = now;
    }

    fn press(&mut self, pose: Pose, now: f64, duration: f64, record: bool) {
        if self.reacting(Pose::Dizzy) { return }
        if record { self.rhythm.tap(pose, self.frame.map(|f| f.1), now) }
        self.last_press = Some((pose, now));
        self.cue = None;
        self.reaction = None;
        self.wake = None;
        self.wheel = Wheel::default();
        if self.paw.is_some_and(|p| now < p.start + p.length) {
            if self.taps.len() < 3 { self.taps.push(pose) } else { self.taps[2] = pose }
        } else {
            self.taps.clear();
            self.paw = Some(Paw { pose, start: now, length: duration.max(0.35) });
        }
    }

    fn buttons(&mut self, mask: u32, mouse: Point, now: f64) -> Option<(Pose, f64)> {
        if self.reacting(Pose::Dizzy) {
            self.held = mask;
            self.drag_origin = None;
            self.dragging = false;
            return None;
        }
        let side = match mask { 1 => Pose::Left, 2 => Pose::Right, _ => Pose::Both };
        if mask & !self.held != 0 && self.last_press.is_none_or(|(p, t)| p != side || now - t > 0.055) {
            self.press(side, now, side.seconds(), true);
        }
        self.held = mask;
        if mask == 1 {
            match self.drag_origin {
                Some(origin) => if distance(origin, mouse) >= 6.0 { self.dragging = true },
                None => self.drag_origin = Some(mouse),
            }
        } else { self.drag_origin = None; self.dragging = false }
        if self.dragging {
            self.paw = None;
            self.taps.clear();
            return None;
        }
        // Give every tap a contact frame, then accelerate a burst.
        if let Some(hit) = self.paw {
            if !self.taps.is_empty() && now - hit.start >= hit.pose.seconds() * 0.48 / 1.7 {
                let next = self.taps.remove(0);
                self.paw = Some(Paw { pose: next, start: now - 0.10 * next.seconds(), length: next.seconds() });
            }
        }
        if let Some(hit) = self.paw {
            let age = (now - hit.start).max(0.0);
            let holding = mask != 0 && hit.pose == side;
            if age < hit.length || holding {
                let rate = if self.taps.is_empty() { 1.0 } else { 1.7 };
                return Some((hit.pose, (age * rate).min(hit.pose.seconds() * if holding { 0.49 } else { 1.0 })));
            }
            self.paw = None;
        }
        (mask != 0).then(|| (side, side.seconds() * 0.49))
    }

    pub fn update(&mut self, i: &Input) -> Point {
        let (now, mouse) = (i.now, i.mouse);
        if !(now.is_finite() && mouse.finite() && i.size.is_finite()) { return self.center }
        if self.frame.is_some_and(|f| f.0 > now) { *self = Motion::default() }
        let bounds = i.screen;
        let size = i.size.max(1.0);
        let mask = i.buttons & 7;
        let companion = i.companion_target;
        let raw_dt = now - self.frame.map_or(now, |f| f.0);
        let dt = raw_dt.min(0.10);
        self.energy(raw_dt);
        let initial = self.frame.is_none();
        let changed = self.frame.is_none_or(|f| f.2 != bounds);
        let previous = self.frame.map_or(mouse, |f| f.1);
        let travel = mouse - previous;
        let gap = raw_dt > 0.30;
        if changed || gap {
            self.rhythm.clear();
            self.sight.reset(mouse, now);
            self.velocity = Point::ZERO;
            self.shake = Shake::default();
            self.last_travel = -100.0;
            self.pivot = -100.0;
            self.brake = -100.0;
        }
        if changed {
            self.prefer_left = false;
            self.notice = Notice::default();
            self.gaze = V3::ZERO;
            self.anchor = mouse;
            self.activity = now;
            self.wake = None;
            self.orbit = Orbit::default();
            if self.reacting(Pose::Dizzy) {
                if initial {
                    self.center = pt(mouse.x + 0.29 * size, mouse.y - 0.30 * size);
                    if let Some(r) = &mut self.reaction { r.at = self.center }
                }
            } else { self.reaction = None }
            if initial { self.began = now; self.entered_at = now }
        }
        self.frame = Some((now, mouse, bounds));
        if let Some(bed) = i.bed.filter(|b| b.finite()) {
            if self.visit_bed(bed, now, mouse, bounds, size, dt, raw_dt, changed, i.auto_rest && i.buttons == 0) {
                self.social.rest(raw_dt, self.den == Den::Asleep);
                return self.center;
            }
        } else if self.den != Den::Away { self.den = Den::Away; self.activity = now }
        let was_social = self.social.holds();
        let click = self.click_point.is_some() || self.paw.is_some() || mask != 0;
        let input = click || self.wheel.has_input() || self.requested_trick.is_some();
        let available = (i.social || self.social.intent.reserved()) && companion.is_some() && i.center_target.is_none()
            && !changed && self.reaction.is_none() && self.orbit.center.is_none() && now >= self.recovery_end
            && self.wake.is_none() && self.cue.is_none() && self.sight.phase == Hunt::Tracking && self.rhythm.active == Trick::None;
        let pose = self.current.pose;
        self.social.step(Scene {
            now, elapsed: raw_dt, pointer: mouse, travel: travel.len(), center: self.center, perch: companion, size,
            yaw: self.yaw, screen: bounds, avoid: i.avoid, landmarks: i.landmarks, pose, stamina: self.stamina,
            tired: self.exhausted,
            engaged: matches!(pose, Pose::Run | Pose::Sprint) || pose.paw() || self.current.trick != Trick::None,
            available,
            can_touch: i.social && i.interest == Interest::Plain && !self.quiet_press && self.current.scroll == V4::ZERO && !self.dragging,
            settled: !self.pursuit.active || self.pursuit.speed < 9.0, input,
            can_choose: i.nap_after == AUTOMATIC_NAP || i.nap_after == 0.0, click,
        });
        if self.social.holds() && available {
            let reset = !was_social || self.social.active_time == 0.0;
            return self.social_frame(now, dt, mouse, size, bounds, reset);
        }
        if was_social && !self.social.holds() {
            self.activity = now;
            self.anchor = mouse;
            self.chase(Chase { hold: true, ..self.stand_still(self.center, bounds, now, size) });
        }
        let dist = distance(mouse, self.anchor);
        // Until the chin is down, an interrupted descent reverses from the
        // current height. Wake starts fully curled and would pull her down.
        let descending = self.current.pose == Pose::Lie && self.notice.active != Interest::Minimize;
        let sleeping = self.current.pose == Pose::Sleep || descending;
        let early_descent = descending && self.current.time < 0.73 * Pose::Lie.seconds();
        let moved = dist > bound(size * 0.07, 5.0, 7.0);
        if moved {
            // A seated cat waits for the delayed destination to leave its
            // resting radius before it starts to get up.
            self.activity = if self.current.pose == Pose::Sit || early_descent { now - 1.001 } else { now };
            self.anchor = mouse;
        } else if i.nap_after != AUTOMATIC_NAP && self.current.pose == Pose::Sit && dist > 2.25 && travel.len() > 0.4 {
            // Watch small adjustments without standing up or napping.
            self.activity = self.activity.max(now - 1.001);
        }
        if self.wheel.has_input() {
            if self.cued(Pose::Groom) { self.cue = None }
            self.rhythm.clear();
        }
        if let Some(cue) = self.cue {
            if cue.pose == Pose::Groom && (moved || mask != 0 || (changed && !initial)) { self.cue = None }
            else if now >= cue.end {
                // The wash finishes sitting. Do not stand up just to sit again.
                if cue.pose == Pose::Groom { self.activity = now - 1.0 }
                self.cue = None;
            }
        }
        self.quiet_press = mask != 0 && (self.quiet_press || i.interest.quiet());
        if self.quiet_press {
            // Text selection and precise drags are work, not a yarn game.
            self.paw = None;
            self.taps.clear();
            self.activity = now;
        }
        let pending = self.click_point.take().filter(|c| now - c.1 <= 0.30).map(|c| c.0);
        let left_down = mask == 1 && self.held & 1 == 0;
        if (left_down || pending.is_some()) && !self.quiet_press && !i.interest.quiet() && self.sight.phase != Hunt::Pouncing {
            let at = pending.unwrap_or(mouse);
            let jumping = !changed && !gap && !self.exhausted && !self.reacting(Pose::Dizzy) && companion.is_some()
                && i.center_target.is_none() && self.sight.leap(at, self.center, size, max_speed(size), now);
            if jumping {
                self.cue = None;
                self.paw = None;
                self.taps.clear();
                self.wheel = Wheel::default();
                self.stamina = (self.stamina - 0.04).max(0.0);
            } else if pending.is_some() { self.press(Pose::Left, now, Pose::Left.seconds(), false) }
        }
        if self.sight.phase == Hunt::Pouncing {
            self.held = mask;
            // Dragging takes over from an unlaunched click.
            if self.quiet_press || self.cue.is_some() || self.reacting(Pose::Dizzy) || mask & 6 != 0
                || (mask == 1 && distance(mouse, self.sight.last_seen.unwrap_or(mouse)) > 8.0 && now - self.sight.since < 0.12) {
                self.sight.reset(mouse, now);
            }
        }
        let hit = self.buttons(if self.quiet_press { 0 } else { mask }, mouse, now);
        // Another button at the end of a drag is still part of that drag.
        self.dragged_this_press = mask != 0 && (self.dragged_this_press || self.dragging);
        let prevent_trick = self.dragged_this_press || self.quiet_press || i.interest.quiet() || self.exhausted
            || self.reaction.is_some() || self.cue.is_some() || self.sight.phase == Hunt::Pouncing
            || now < self.recovery_end || i.center_target.is_some();
        let demo = self.requested_trick.take();
        self.rhythm.tick(now, mouse, mask, prevent_trick, demo);
        let playing = self.rhythm.active != Trick::None;
        if playing { self.paw = None; self.taps.clear() }
        let user_action = hit.is_some() || self.dragging || self.cue.is_some() || self.sight.phase == Hunt::Pouncing || playing;
        let scroll_pose = self.wheel.tick(now, dt, self.yaw, user_action || moved || self.quiet_press || self.reacting(Pose::Dizzy));
        let busy = (user_action || scroll_pose.is_some()) && !self.reacting(Pose::Dizzy);
        // The pointer is an input to gesture detection and waking. Its speed
        // is never used as Mona's own speed or stride clock.
        if !changed && !gap && dt > 0.0 {
            self.velocity = self.velocity + (travel * (1.0 / dt) - self.velocity) * (1.0 - (-dt / 0.045).exp());
        }
        let speed = self.velocity.len();
        if busy {
            if scroll_pose != Some(Pose::Sleep) {
                self.activity = if scroll_pose == Some(Pose::Sit) { now - 1.001 } else { now };
            }
            // Measure cumulative movement from the start of the demonstration.
            if !self.cued(Pose::Groom) { self.anchor = mouse }
            self.wake = None;
            self.reaction = None;
            self.shake = Shake::default();
            self.orbit.clear();
            self.pivot = -100.0;
            self.brake = -100.0;
        } else if !changed {
            if sleeping && !early_descent && moved && self.wake.is_none() && self.reaction.is_none() {
                self.wake = Some(Wake { start: now, origin: previous, quick: dist > 26.0 || (dist > 8.0 && speed > 260.0), offset: 0.0 });
            }
            if self.quiet_press { self.shake = Shake::default(); self.orbit.clear() }
            else if self.wake.is_none() { self.gestures(previous, mouse, now, raw_dt) }
        }
        let waking = self.wake_time(now, mouse, speed);
        if waking.is_some() || self.reaction.is_some() || self.orbit.center.is_some() { self.activity = now; self.anchor = mouse }
        let can_see = companion.is_some() && !changed && !gap && !busy && !self.quiet_press && !sleeping && waking.is_none()
            && self.reaction.is_none() && self.orbit.center.is_none() && now >= self.recovery_end;
        self.sight.scan(mouse, self.center, self.yaw, self.gaze[0] as f64, now, size, can_see);
        let searching = self.sight.phase.looking();
        if self.sight.phase != Hunt::Tracking { self.activity = now; self.pivot = -100.0; self.brake = -100.0 }
        let old_center = self.center;
        let old_yaw = self.yaw;
        let resting_still = (sleeping || self.wash.is_some()) && !moved && !busy && !changed;
        let freeze = resting_still || waking.is_some() || self.cued(Pose::Groom);
        let pouncing = self.sight.phase == Hunt::Pouncing;
        let waiting = searching || (pouncing && self.sight.progress < 0.16);
        let remembered = if searching { self.sight.last_seen.unwrap_or(self.center) } else { mouse };
        let exact = if waiting { None } else { self.sight.landing.or(i.center_target) };
        self.pursue(remembered, bounds, size, now, dt, changed, gap, freeze || waiting, busy || searching, exact,
                    if waiting { Some(self.center) } else { companion });
        let mut decision = self.resolve(now, size, i.nap_after, i.allow_idle_wash, hit, scroll_pose, waking);
        if pouncing && self.sight.phase == Hunt::Pouncing {
            decision = Transition::at(State::Interaction, Pose::Both, self.sight.progress * Pose::Both.seconds());
        } else if searching {
            decision = Transition::at(State::Interaction, Pose::Idle, now - self.sight.since);
        } else if playing {
            decision = Transition::at(State::Interaction, self.rhythm.active.base(), now - self.rhythm.began);
        }
        // An observation may decorate a settled cat, never interrupt a
        // chase, sleep, an explicit click, or an unfinished fall.
        let open = self.sight.phase == Hunt::Tracking && decision.state == State::Resting
            && !matches!(decision.pose, Pose::Lie | Pose::Groom) && !self.exhausted
            && companion.is_none_or(|c| distance(self.center, c) < (size * 0.2).max(13.0));
        if let Some((pose, clock)) = self.notice.observe(if searching { Interest::Plain } else { i.interest }, now, open) {
            decision = Transition::at(State::Interaction, pose, clock);
        }
        self.home_yaw = companion.map(|_| 0.84 * bound((remembered.x - self.center.x) / (size * 0.52).max(1.0), -1.0, 1.0));
        self.enter(decision.state, now);
        let next = decision.pose;
        let mut clock = decision.clock;
        let focus = match self.state {
            State::Sleeping => 0.0,
            State::Dizzy => 0.08,
            State::Circling => 0.68,
            State::Resting => 0.52,
            _ => 1.0,
        };
        self.attention += (focus - self.attention) * (1.0 - (-raw_dt / 0.34).exp());
        let look = if playing { Some(0.32 * self.home_yaw.unwrap_or(0.0)) } else { self.sight.aim };
        self.orient(remembered, now, dt, next, changed, look);
        if self.state == State::Circling || searching {
            self.turn_phase = (self.turn_phase + angle(self.yaw - old_yaw).abs() / (PI / 2.0)) % 1.0;
        }
        self.body_velocity = if !changed && raw_dt > 0.0 { (self.center - old_center) * (1.0 / raw_dt) } else { Point::ZERO };
        if next.is_gait() && clock.is_none() {
            self.advance(next, distance(self.center, old_center), size, dt);
            clock = Some(self.phase * next.seconds());
        } else {
            self.lift *= (-dt / 0.045).exp();
            self.stride_scale += (1.0 - self.stride_scale) * (1.0 - (-dt / 0.075).exp());
        }
        let doubt = if self.orbit.center.is_none() { 0.0 } else { 0.48 + 0.52 * smooth((self.orbit.progress - 4.3) / 4.0) };
        self.confusion += (doubt - self.confusion) * (1.0 - (-dt / 0.09).exp());
        if self.confusion < 0.005 { self.confusion = 0.0 }
        // If a wash is interrupted before the first ear stroke, offer another
        // chance soon instead of wasting a full minute.
        let automatic = i.nap_after == AUTOMATIC_NAP;
        if let (Some(wash), None) = (self.wash, decision.wash) {
            let visible = if wash == Wash::Full { 3.32 } else { wash.duration() * 0.75 };
            if now - self.began < visible { self.groom_ready = now + 1.5 }
            else if automatic || (i.nap_after > 0.0 && i.nap_after < 15.0) { self.wash_index = (self.wash_index + 1) % Wash::ALL.len() }
        }
        if decision.wash.is_some() && self.wash.is_none() { self.groom_ready = now + if automatic { 36.0 } else { 60.0 } }
        self.wash = decision.wash;
        // Hold the natural nap clock at the start of the seated rest.
        if self.wash.is_some() && automatic { self.activity = now - 1.001 }
        if let (Pose::Groom, Some(cue)) = (next, self.cue) { self.groom_ready = cue.start + 60.0 }
        let (old_pose, old_expression, old_presence) = (self.current.pose, self.current.expression, self.current.touch_presence);
        self.current = self.present(next, clock, now, changed);
        if !changed && old_pose == next { self.current.expression = old_expression.approaching(Expression::default(), dt) }
        self.current.touch_presence = old_presence * (-dt / 0.11).exp();
        let engaged = (self.state == State::Resting || scroll_pose.is_some_and(|p| p != Pose::Sleep) || self.notice.active != Interest::Plain)
            && !matches!(next, Pose::Lie | Pose::Groom);
        let mut wanted = V3::ZERO;
        if engaged && companion.is_some() {
            // The head follows movements smaller than the first step.
            wanted[0] = (0.19 * bound((mouse.x - self.center.x) / size, -1.0, 1.0)) as f32;
            wanted[1] = (0.27 * bound((mouse.y - self.center.y) / size, -1.0, 1.0)) as f32;
        }
        let m = &mut self.current;
        if scroll_pose.is_some() { m.scroll = self.wheel.response }
        m.hunt = self.sight.phase;
        m.hunt_time = self.sight.progress;
        m.trick = self.rhythm.active;
        m.trick_phase = self.rhythm.progress;
        m.trick_side = self.rhythm.side;
        if self.sight.phase == Hunt::Pouncing { m.pounce = self.sight.progress as f32 }
        if searching {
            m.confusion = 0.44 * smooth((now - self.sight.since) / 0.17);
            m.spin_sign = if self.spin < 0.0 { -1.0 } else { 1.0 };
        }
        wanted += self.sight.glance;
        m.interest = self.notice.active;
        m.emphasis = self.notice.emphasis;
        wanted += self.notice.expression;
        self.gaze += (wanted - self.gaze) * (1.0 - (-dt / 0.078).exp()) as f32;
        // Paw and tongue placement need the rig's exact head transform
        // throughout the wash, so fade out the pointer look.
        m.gaze = if next == Pose::Groom { self.gaze * (1.0 - m.blend) as f32 } else { self.gaze };
        self.center
    }

    /// Resolve from the previous state and the current observations without
    /// side effects. Only enter() commits the result and releases old locks.
    #[allow(clippy::too_many_arguments)]
    fn resolve(&self, now: f64, size: f64, nap_after: f64, idle_wash: bool, hit: Option<(Pose, f64)>,
               scroll_pose: Option<Pose>, waking: Option<f64>) -> Transition {
        use State::*;
        if let Some(r) = self.reaction {
            return Transition::at(if r.pose == Pose::Dizzy { Dizzy } else { Interaction }, r.pose, now - r.start);
        }
        if self.dragging { return Transition::new(Interaction, Pose::Yarn) }
        if let Some((pose, clock)) = hit { return Transition::at(Interaction, pose, clock) }
        if let Some(cue) = self.cue { return Transition::at(Interaction, cue.pose, now - cue.start) }
        if let Some(p) = scroll_pose { return Transition::new(if p == Pose::Sleep { Sleeping } else { Interaction }, p) }
        if now < self.recovery_end { return Transition::new(Recovering, self.pace(size)) }
        if let Some(t) = waking { return Transition::at(Waking, Pose::Wake, t) }
        if self.orbit.center.is_some() { return Transition::new(Circling, Pose::Idle) }

        let chasing = if self.exhausted { Fatigued } else { Locomotion };
        let quiet = (now - self.activity).max(0.0);
        if now - self.pivot < Pose::Pivot.seconds() { return Transition::new(chasing, Pose::Pivot) }
        if now - self.brake < Pose::Brake.seconds() { return Transition::new(chasing, Pose::Brake) }
        if self.pursuit.active { return Transition::new(chasing, self.pace(size)) }
        let automatic = nap_after == AUTOMATIC_NAP;
        let deadline = if automatic { USUAL_NAP } else { nap_after };
        if deadline > 0.0 && quiet >= deadline { return Transition::new(Sleeping, Pose::Sleep) }
        if quiet < 1.0 { return Transition::new(Resting, Pose::Idle) }

        let short = !automatic && deadline > 0.0 && deadline < 15.0;
        let lying = (deadline - Pose::Lie.seconds()).max(1.0);
        let left = if deadline > 0.0 { lying - quiet } else { f64::INFINITY };
        // A late frame never starts halfway into a wash.
        if let Some(wash) = self.wash.filter(|w| now - self.began < w.duration()) {
            return Transition::wash(wash, now - self.began);
        }
        let descending = self.current.pose == Pose::Lie && self.state == Resting;
        let ready = idle_wash && self.wash.is_none() && now >= self.groom_ready && !self.exhausted;
        if ready && automatic && quiet >= 1.6 && quiet < deadline - 0.45 && !descending {
            if self.notice.active != Interest::Plain { return Transition::new(Resting, Pose::Sit) }
            return Transition::wash(Wash::ALL[self.wash_index], 0.0);
        }
        if ready && self.notice.active == Interest::Plain {
            if short && quiet >= 1.20 && quiet < lying {
                let ear = if self.wash_index % 2 == 0 { Wash::RightEar } else { Wash::LeftEar };
                if deadline - quiet >= ear.duration() + 1.10 { return Transition::wash(ear, 0.0) }
            }
            if !automatic && !short && quiet >= 2.8 && left >= Wash::Full.duration() + 0.2 {
                return Transition::wash(Wash::Full, 0.0);
            }
        }
        if deadline > 1.0 && quiet + 1e-9 >= lying {
            // Ease down from the actual end of a short wash.
            let mut start = lying;
            if short && self.wash.is_some() { start = quiet }
            if short && descending { start = lying.max(self.began - self.activity) }
            let progress = unit((quiet - start) / (deadline - start).max(0.001));
            return Transition::at(Resting, Pose::Lie, (0.30 + 0.70 * progress) * Pose::Lie.seconds());
        }
        let sniff = (quiet - 1.0) % 15.0 - 8.0;
        if sniff >= 0.0 && sniff < Pose::Sniff.seconds() && left >= Pose::Sniff.seconds() - sniff {
            return Transition::at(Resting, Pose::Sniff, sniff);
        }
        Transition::new(Resting, Pose::Sit)
    }

    fn wake_time(&mut self, now: f64, mouse: Point, speed: f64) -> Option<f64> {
        let mut w = self.wake?;
        let moved = distance(w.origin, mouse);
        if !w.quick && (moved > 26.0 || (moved > 8.0 && speed > 260.0)) {
            w = Wake { offset: now - w.start, start: now, quick: true, ..w };
            self.wake = Some(w);
        }
        let full = Pose::Wake.seconds();
        let age = now - w.start;
        if (w.quick && (age >= 0.26 || w.offset >= full * 0.35)) || age >= full {
            self.wake = None;
            self.activity = now;
            return None;
        }
        Some(if w.quick { w.offset + (full * 0.35 - w.offset) * (age / 0.26) } else { age })
    }

    /// Select from actual ground speed, with separate entry/exit thresholds.
    fn pace(&self, size: f64) -> Pose {
        if !self.pursuit.active { return Pose::Idle }
        let speed = self.pursuit.speed / (size / 78.0).sqrt();
        let p = self.current.pose;
        let falling = matches!(p, Pose::Sprint | Pose::Run);
        let trotting = falling || p == Pose::Trot;
        if !self.exhausted {
            if speed >= if p == Pose::Sprint { 324.0 } else { 403.0 } { return Pose::Sprint }
            if speed >= if falling { 86.0 } else { 107.0 } { return Pose::Run }
        }
        if speed >= if trotting { 56.0 } else { 68.0 } { return Pose::Trot }
        if speed >= if trotting || p == Pose::Walk { 21.0 } else { 28.0 } { return Pose::Walk }
        Pose::Creep
    }

    fn advance(&mut self, pose: Pose, travelled: f64, size: f64, dt: f64) {
        if dt <= 0.0 { return }
        let (length, reach_rate, max_rate) = match pose {
            Pose::Creep => (0.80, 0.95, 2.15),
            Pose::Walk => (WALK_LENGTH, 2.4, 3.5),
            Pose::Trot => (1.88, 2.65, 3.85),
            Pose::Run => (2.76, 2.9, 4.6),
            _ => (3.45, 3.1, 4.6),
        };
        let cycles = travelled / (size * length / 3.86);
        let reach = bound(cycles / (dt * reach_rate), 0.70, 1.32);
        self.stride_scale += (reach - self.stride_scale) * (1.0 - (-dt / 0.060).exp());
        let desired = cycles / (self.stride_scale * dt);
        let bounding = matches!(pose, Pose::Sprint | Pose::Run);
        let ratio = self.pursuit.speed / max_speed(size);
        let excess = if bounding { smooth((ratio - 0.66) / 0.34) } else { 0.0 };
        // At extreme speed allocate more of each cycle to the two flight
        // phases, leaving the foot contacts readable.
        let steps = ((dt * 180.0).ceil() as usize).max(1);
        for _ in 0..steps {
            let air = (self.phase * 2.0 * PI).cos().powi(2);
            let cap = if self.state == State::Fatigued { 2.2 } else { max_rate + excess * (0.7 - 1.10 * air) };
            self.phase = (self.phase + desired.min(cap) * dt / steps as f64) % 1.0;
        }
        let airborne = excess * (self.phase * 2.0 * PI).cos().powi(2);
        self.lift += (airborne - self.lift) * (1.0 - (-dt / 0.024).exp());
    }

    #[allow(clippy::too_many_arguments)]
    fn pursue(&mut self, mouse: Point, screen: Rect, size: f64, now: f64, dt: f64, snap: bool, gap: bool, hold: bool,
              busy: bool, center_target: Option<Point>, companion: Option<Point>) {
        let limits = screen.room(size);
        let edge = (limits.max_x() - mouse.x) / size;
        self.prefer_left = edge < if self.prefer_left { 0.65 } else { 0.33 };
        // This continuous offset is stationary when the mouse is still.
        let offset = 2.0 * smooth((edge - 0.19) / 1.06) - 1.0;
        let target = limits.clamp(center_target.or(companion)
            .unwrap_or(pt(mouse.x + size * 0.29 * offset, mouse.y - size * 0.30)));
        let at = self.reaction.map(|r| r.at);
        let lock = if self.reacting(Pose::Purr) { companion.or(at) } else { at.or(self.orbit.center) };
        self.chase(Chase { target, lock, screen: limits, now, dt, size, snap, reset_history: gap, stamina: self.stamina,
                           tired: self.exhausted, attention: self.attention, hold, exact: center_target.is_some() });
        if lock.is_some() { return }
        let p = &self.pursuit;
        if p.active {
            self.last_travel = now;
            if now - self.pivot < 0.24 && p.gap > 22.0 {
                self.heading = (p.goal.x - self.center.x).atan2(self.center.y - p.goal.y);
            } else if let Some(direction) = p.heading {
                let tolerance = 0.21 * (1.0 - smooth((p.speed - 24.0) / 48.0));
                let axis = (direction / (PI / 2.0)).round() * (PI / 2.0);
                let aim = if (direction - axis).abs() < tolerance { axis } else { direction };
                if angle(aim - self.heading).abs() > tolerance { self.heading = angle(aim) }
            }
            if p.speed > 110.0 && p.gap > size * 0.65 { self.brake = -100.0 }
            // A long run must not turn into a nap while still chasing.
            if p.speed > 2.5 || p.gap > size * 0.35 { self.activity = now }
        }
        if !busy && self.wake.is_none() {
            if p.reversing && now - self.pivot > 0.33 { self.pivot = now; self.brake = -100.0 }
            else if p.braking && now - self.pivot > 0.30 && now - self.brake > 0.35 { self.brake = now }
        }
    }

    fn orient(&mut self, mouse: Point, now: f64, dt: f64, next: Pose, snap: bool, facing: Option<f64>) {
        let home = self.home_yaw.unwrap_or(if self.prefer_left { 0.68 } else { -0.68 });
        let locked = self.reaction.is_some() || self.orbit.center.is_some();
        let idle = now - self.last_travel;
        let mut aim = if idle > 0.5 { home } else { self.heading };
        if let Some(r) = self.reaction {
            aim = if r.pose == Pose::Dizzy { -0.45 * self.spin_sign } else { home };
        } else if let Some(c) = self.orbit.center {
            aim = (mouse.x - c.x).atan2(c.y - mouse.y);
        } else if next == Pose::Groom {
            // Hold this heading even if the resting pointer drifts.
            if self.current.pose != Pose::Groom || snap {
                self.wash_yaw = if home < 0.0 { -Pose::GROOM_YAW } else { Pose::GROOM_YAW };
            }
            aim = self.wash_yaw;
        } else if let Some(f) = facing.filter(|f| f.is_finite()) {
            aim = f;
        } else if self.notice.active != Interest::Plain || next.paw() || next.at_rest() || matches!(next, Pose::Meow | Pose::Wake) {
            aim = home;
        } else if next == Pose::Roll { aim = if self.yaw.sin() < 0.0 { -1.13 } else { 1.13 } }
        // Keep the selected turn direction through 180 degrees. Prefer the
        // camera-facing arc on an about-turn.
        let orbiting = self.orbit.center.is_some() && self.reaction.is_none();
        if snap && !locked {
            self.yaw = if next == Pose::Groom { aim } else { home };
            self.spin = 0.0;
            self.bank = 0.0;
            self.turn_side = 0.0;
            return;
        }
        let steps = ((dt * 160.0).ceil() as usize).max(1);
        let h = dt / steps as f64;
        let settling = idle > 0.5 && next == Pose::Idle && !self.pursuit.active && self.sight.phase == Hunt::Tracking;
        let max_spin = if self.den.occupied() { 3.8 } else if self.den == Den::Returning { 8.0 }
            else if orbiting { (self.orbit.rate * 0.77).min(7.0) } else if settling { 5.8 } else { 17.0 };
        for _ in 0..steps {
            let mut diff = angle(aim - self.yaw);
            if orbiting {
                let side = self.orbit.side;
                if diff * side < -0.26 { diff += 2.0 * PI * side }
                self.turn_side = 0.0;
            } else {
                if diff.abs() > 2.60 && self.turn_side == 0.0 { self.turn_side = if self.yaw.sin() > 0.0 { -1.0 } else { 1.0 } }
                if diff.abs() < 1.5 { self.turn_side = 0.0 }
                if self.turn_side * diff < 0.0 { diff += 2.0 * PI * self.turn_side }
            }
            let response = if next == Pose::Dizzy { 8.5 } else { 21.0 * (0.65 + 0.35 * self.attention) };
            self.spin = bound(self.spin + (response * response * diff - 2.0 * response * self.spin) * h, -max_spin, max_spin);
            self.yaw = angle(self.yaw + self.spin * h);
        }
        self.bank += (self.spin / 17.0 - self.bank) * (1.0 - (-dt / 0.046).exp());
    }

    fn present(&mut self, next: Pose, time: Option<f64>, now: f64, snap: bool) -> Moment {
        // A queued tap, or selecting Groom twice, can rewind the same clip.
        let old = self.current.pose;
        let replay = next == old && (next.paw() || next == Pose::Groom) && time.is_some_and(|t| t + 0.01 < self.current.time);
        if next != old || replay || snap {
            let leaving_wash = self.current.source.iter().any(|s| s.pose == Pose::Groom);
            let duration = if self.den == Den::Returning && next == Pose::Walk { if old.at_rest() { 0.30 } else { 0.18 } }
                else if old == Pose::Groom { if next.paw() { 0.18 } else { 0.24 } }
                else if next == Pose::Groom { if old == Pose::Sit { 0.22 } else { 0.30 } }
                else if next.paw() { if old.at_rest() { 0.145 } else if old.paw() { 0.09 } else { 0.075 } }
                else if matches!(next, Pose::Pivot | Pose::Brake) { 0.12 }
                else if next == Pose::Wake { if old == Pose::Lie { 0.16 } else { 0.080 } }
                else if old == Pose::Lie && next == Pose::Sleep { 0.10 }
                else if next == Pose::Sit { if old == Pose::Idle { 0.34 } else { 0.20 } }
                else if next.is_gait() { if leaving_wash { 0.21 } else if old.is_gait() { 0.11 } else { 0.13 } }
                else if matches!(next, Pose::Dizzy | Pose::Purr) { 0.10 }
                else { 0.17 };
            // An accelerating cat can pass through four gaits while getting
            // up. Do not restart that rise at each speed threshold.
            if snap { self.transition = None }
            else if !(leaving_wash && old.is_gait() && next.is_gait()) {
                // Carry the pose that was actually visible.
                let mut layers = self.current.source.clone();
                if layers.is_empty() || self.current.blend > 0.001 { layers.push(PoseSample::new(&self.current)) }
                // Keep input bursts bounded.
                if layers.len() > 6 {
                    let (mut least, mut remaining, mut minimum) = (0, 1.0, 1.0);
                    for i in (0..layers.len()).rev() {
                        let share = remaining * if i == 0 { 1.0 } else { layers[i].weight };
                        if share < minimum { minimum = share; least = i }
                        remaining -= share;
                    }
                    layers.remove(least);
                }
                self.transition = Some(Blend { source: layers, start: now, duration });
            }
            self.began = now;
        }
        let age = (now - self.began).max(0.0);
        let mut m = Moment::new(next, time.unwrap_or(age).max(0.0), self.yaw);
        if let Some(t) = self.transition.as_ref().filter(|t| now - t.start < t.duration && !t.source.is_empty()) {
            m.source = t.source.clone();
            m.blend = smooth((now - t.start) / t.duration);
            let last = m.source.last_mut().unwrap();
            // Keep feet on the same distance clock when changing gaits.
            if last.pose.is_gait() && next.is_gait() && age > 0.0 { last.time = last.pose.seconds() * m.time / next.seconds() }
            m.previous = Some(last.pose);
            m.previous_time = last.time;
        } else { self.transition = None }
        m.stride_scale = self.stride_scale;
        m.lift = self.lift;
        m.bank = self.bank;
        m.confusion = self.confusion;
        m.circling = self.orbit.center.is_some() && self.reaction.is_none();
        m.spin_sign = self.spin_sign;
        m.turn_phase = self.turn_phase;
        m
    }

    fn gestures(&mut self, previous: Point, point: Point, now: f64, dt: f64) {
        if let Some(r) = self.reaction {
            if distance(point, r.at) <= r.radius { self.away_since = None }
            else if self.away_since.is_none() { self.away_since = Some(now) }
            let escaped = r.pose == Pose::Purr && now - self.away_since.unwrap_or(now) >= 0.14;
            if now - r.start >= r.pose.seconds() || escaped {
                self.reaction = None;
                self.away_since = None;
                self.cooldown = now + 1.2;
                self.brake = -100.0;
                self.pivot = -100.0;
                if r.pose == Pose::Dizzy { self.recovery_end = now + 0.5 }
                self.shake = Shake::default();
                self.orbit.pause(now);
                self.activity = now;
                return;
            }
            if r.pose == Pose::Dizzy { return }
        }
        if now < self.cooldown { self.orbit.suppress(point, now); return }
        if self.reaction.is_none() {
            if self.orbit.tick(point, now, self.stamina) {
                self.spin_sign = self.orbit.side;
                let at = self.orbit.center.unwrap_or(self.center);
                self.reaction = Some(Reaction { pose: Pose::Dizzy, start: now, at, radius: 40.0 });
                self.orbit.pause(now);
                self.shake = Shake::default();
                return;
            }
            if self.orbit.center.is_some() {
                self.spin_sign = self.orbit.side;
                self.shake = Shake::default();
                return;
            }
        }
        if let Some((pose, at, radius)) = self.shake.tick(previous, point, now, dt) {
            if self.reaction.is_none() || pose == Pose::Dizzy {
                self.away_since = None;
                self.reaction = Some(Reaction { pose, start: now, at, radius });
                self.spin_sign = if point.x < previous.x { -1.0 } else { 1.0 };
                self.orbit.pause(now);
            }
        }
    }

    /// Social decisions hold a destination for a whole action and use the
    /// same gait, steering and blend as pursuit.
    fn social_frame(&mut self, now: f64, dt: f64, mouse: Point, size: f64, screen: Rect, reset: bool) -> Point {
        let old = self.center;
        let intent = self.social.intent;
        let age = self.social.active_time;
        if self.wash.take().is_some() { self.groom_ready = now + 1.5 }
        self.anchor = mouse;
        self.activity = now;
        self.velocity = Point::ZERO;
        self.pivot = -100.0;
        self.brake = -100.0;
        self.sight.reset(mouse, now);
        self.orbit.suppress(mouse, now);
        self.rhythm.clear();
        self.notice = Notice::default();
        self.shake = Shake::default();
        self.wheel = Wheel::default();
        self.paw = None;
        self.taps.clear();
        self.requested_trick = None;
        self.click_point = None;
        self.last_press = None;
        self.held = 0;
        self.quiet_press = false;
        self.drag_origin = None;
        self.dragging = false;
        if reset { self.chase(Chase { hold: true, ..self.stand_still(self.center, screen, now, size) }) }
        let mut desired = self.social.facing;
        let mut clock = None;
        let mut pose = Pose::Sit;
        let mut look = V3::ZERO;
        let expression = self.social.expression(self.yaw);
        let direction = if mouse.x < self.center.x { -1.0 } else { 1.0 };
        let side = self.social.side;
        match intent {
            Intent::Inspect | Intent::Enjoy => {
                if self.social.zone == Some(crate::touch::TouchZone::Back)
                    || (intent == Intent::Inspect && self.current.pose == Pose::Idle) { pose = Pose::Idle }
                if intent == Intent::Inspect {
                    look = v3(side as f32 * 0.16, 0.11, 0.06);
                    if self.social.rousing && age < 0.54 { pose = Pose::Wake; clock = Some(age * 1.72) }
                }
            }
            Intent::Watch => {
                desired = direction * 0.78;
                look = v3(direction as f32 * 0.21, 0.12, 0.08);
            }
            Intent::Alone => {
                if (2.0..5.62).contains(&age) {
                    pose = Pose::Groom;
                    clock = Some(5.94 + age - 2.0);
                    self.home_yaw = Some(direction);
                } else {
                    let glance = smooth((age - 0.48) / 0.4) * smooth((1.65 - age) / 0.36);
                    look = v3((direction * glance * 0.53) as f32, 0.04, 0.0);
                    if age >= 5.62 { desired = -direction * 0.67 }
                }
            }
            Intent::Play => {
                pose = if age < 0.42 { Pose::Creep } else { Pose::Idle };
                desired = side * 0.62;
                look = v3(side as f32 * 0.14, 0.16, 0.08);
            }
            Intent::Startle => pose = Pose::Idle,
            _ => {}
        }
        let goal = self.social.target;
        if let Some(goal) = goal {
            desired = (goal.x - self.center.x).atan2(self.center.y - goal.y);
            if intent != Intent::Flee {
                self.pursuit.walk_home(&mut self.center, goal, size, self.exhausted, age, dt);
                pose = Pose::Walk;
            } else if age < 0.15 {
                pose = Pose::Creep;
            } else {
                self.pursue(mouse, screen, size, now, dt, false, false, false, true, Some(goal), None);
                pose = if self.pursuit.active { self.pace(size) }
                    else if distance(self.center, goal) > 1.0 { Pose::Creep } else { Pose::Idle };
            }
            if distance(old, goal) < 2.0 { desired = self.heading }
            self.heading = desired;
            self.last_travel = now;
        }
        let moving = pose.is_gait() && goal.is_some();
        self.enter(if moving { if self.exhausted { State::Fatigued } else { State::Locomotion } }
            else if matches!(intent, Intent::Alone | Intent::Lounge) { State::Resting } else { State::Interaction }, now);
        self.attention += (if intent == Intent::Alone { 0.30 } else { 0.94 } - self.attention) * (1.0 - (-dt / 0.33).exp());
        self.orient(mouse, now, dt, pose, false, Some(desired));
        self.body_velocity = if dt > 0.0 { (self.center - old) * (1.0 / dt) } else { Point::ZERO };
        if pose.is_gait() {
            self.advance(pose, distance(old, self.center), size, dt);
            clock = Some(self.phase * pose.seconds());
        } else {
            self.lift *= (-dt / 0.055).exp();
            self.stride_scale += (1.0 - self.stride_scale) * (1.0 - (-dt / 0.075).exp());
        }
        let (old_expression, presence) = (self.current.expression, self.current.touch_presence);
        self.current = self.present(pose, clock, now, false);
        self.current.expression = old_expression.approaching(expression, dt);
        self.gaze += (look - self.gaze) * (1.0 - (-dt / 0.09).exp()) as f32;
        self.current.gaze = if pose == Pose::Groom { V3::ZERO } else { self.gaze };
        let touching = intent.receptive() || matches!(intent, Intent::Lounge | Intent::Startle);
        self.current.touch_presence = presence + (if touching { 1.0 } else { 0.0 } - presence) * (1.0 - (-dt / 0.09).exp());
        if intent == Intent::Play && (0.43..=1.03).contains(&age) { self.current.pounce = ((age - 0.43) / 0.60) as f32 }
        self.center
    }
}
