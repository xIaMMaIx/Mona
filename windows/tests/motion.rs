//! Input traces replayed without a window, system input or wall-clock delays.
//! Ported from the original project's MotionTests, HuntTests and TrickTests.
use mona::geom::*;
use mona::motion::*;
use mona::pose::*;
use std::collections::HashSet;
use std::f64::consts::PI;

struct Trace { cat: Motion, screen: Rect, size: f64, nap: f64 }
impl Trace {
    fn new() -> Self { Trace { cat: Motion::default(), screen: rect(-50000., -50000., 100000., 100000.), size: 78., nap: 4.3 } }
    fn nap(nap: f64) -> Self { Trace { nap, ..Self::new() } }
    fn s(&self) -> Snapshot { self.cat.snapshot() }
    fn step(&mut self, t: f64, x: f64, y: f64, buttons: u32) -> Moment {
        let c = self.cat.update(&Input { now: t, mouse: pt(x, y), screen: self.screen, size: self.size, buttons,
                                         nap_after: self.nap, ..Default::default() });
        let (s, m) = (self.s(), self.cat.moment().clone());
        let b = self.screen.room(self.size);
        assert!(c.x >= b.x && c.x <= b.max_x() && c.y >= b.y && c.y <= b.max_y());
        assert!(s.position == c && s.velocity.finite() && s.yaw == m.yaw && m.yaw.abs() <= PI);
        assert!(m.time >= 0. && m.time.is_finite() && m.previous_time >= 0.);
        assert!(m.bank.abs() <= 1. && m.stride_scale >= 0.70 && m.stride_scale <= 1.32);
        assert!([s.attention, s.stamina, s.confusion, m.blend, m.lift].iter().all(|v| (0. ..=1.).contains(v)));
        assert!(m.circling == (s.state == State::Circling) && s.spin.abs() <= 17.001);
        m
    }
}

#[test]
fn circles_confuse_then_topple_her() {
    for fps in [24, 30, 45, 60, 120] {
        for radius in [18., 42., 78., 140., 280.] {
            for period in [0.42, 0.85, 1.25, 2.1, 3.6] {
                for dir in [-1., 1.] {
                    let mut t = Trace::new();
                    t.size = 128.;
                    let (mut locked, mut confused, mut dizzy) = (false, false, false);
                    let info = format!("fps {fps} radius {radius} period {period} dir {dir}");
                    for i in 0..=(2.5 * period * fps as f64) as usize {
                        let now = i as f64 / fps as f64;
                        let a = dir * now * 2. * PI / period;
                        let m = t.step(now, -823. + radius * a.cos(), 457. + radius * a.sin(), 0);
                        let s = t.s();
                        if s.state == State::Circling {
                            assert!(s.locked && !dizzy, "{info}");
                            locked = true;
                            confused |= m.confusion > 0.26;
                            assert!(s.velocity.len() <= max_speed(t.size) + 1e-6, "{info}");
                            if now - s.entered_at > 0.75 { assert!(s.velocity.len() < 8., "{info}") }
                        }
                        if s.state == State::Dizzy { assert!(s.locked && m.spin_sign == dir, "{info}"); dizzy = true }
                    }
                    assert!(locked && confused && dizzy, "{info}");
                }
            }
        }
    }
}

#[test]
fn a_fall_cannot_be_interrupted_and_rearms_once() {
    let mut t = Trace::new();
    for j in 0..=180 {
        let a = j as f64 / 60. * 2. * PI;
        t.step(j as f64 / 60., 104. * a.cos() + 2. * (17. * a).cos(), 77. * a.sin() + 1.4 * (11. * a).cos(), 0);
    }
    assert_eq!(t.s().state, State::Dizzy);
    let (time, center) = (t.s().entered_at, t.s().position);
    for j in 181..=((time + 3.59) * 60.) as usize {
        let now = j as f64 / 60.;
        if j == 192 { t.cat.trigger(Pose::Meow, now, 1.1, None) }
        if j == 203 { t.cat.scroll(pt(0., 11.), now) }
        let m = t.step(now, 550., 310., (j % 16 == 0) as u32);
        assert!(m.pose == Pose::Dizzy && t.s().entered_at == time && distance(center, t.s().position) < 2.);
    }
    t.step(time + 3.61, 550., 310., 0);
    assert!(t.s().state == State::Recovering && !t.s().locked && t.s().cooldown > 1.);
    for j in 1..=133 { t.step(time + 3.61 + j as f64 / 60., 550., 310., 0); }
    assert!((t.s().position.x - 550.).abs() < 65.);

    let (mut t, mut falls) = (Trace::new(), 0);
    for j in 0..=1140 {
        let now = j as f64 / 60.;
        let a = now * 2. * PI;
        let before = t.s().state;
        if now > 13. && now < 14. { t.step(now, 90., 0., 0) } else { t.step(now, 90. * a.cos(), 90. * a.sin(), 0) };
        if before != State::Dizzy && t.s().state == State::Dizzy { falls += 1 }
        if now > 2. && now < 14. { assert_eq!(falls, 1, "at {now}") }
    }
    assert_eq!(falls, 2);
    for dir in 0..8 {
        let mut t = Trace::new();
        let a = dir as f64 * PI / 4.;
        for i in 0..=720 {
            let n = i as f64 / 60.;
            t.step(n, n * 910. * a.cos() + (19. * n).sin(), n * 910. * a.sin() + 2. * (31. * n).sin(), 0);
            assert!(!t.s().locked, "line {dir} at {n}");
        }
    }
}

#[test]
fn rest_follows_the_nap_clock() {
    use Pose::*;
    let mut p = Trace::new();
    p.step(0., 0., 0., 0);
    let mut at = |t, x| p.step(t, x, 0., 0);
    assert_eq!(at(0.98, 0.).pose, Idle);
    assert_eq!(at(1.01, 0.).pose, Sit);
    assert_eq!(at(2.19, 0.).pose, Sit);
    let lie = at(2.20, 0.);
    assert!(lie.pose == Lie && (lie.time - 0.63).abs() < 0.001);
    assert_eq!(at(4.29, 0.).pose, Lie);
    assert_eq!(at(4.31, 0.).pose, Sleep);
    for i in 1..=120 { assert_eq!(at(4.31 + i as f64 / 60., if i % 2 == 0 { -2. } else { 3. }).pose, Sleep) }
    assert_eq!(at(6.35, 7.).pose, Wake);
    assert_eq!(at(7.35, 7.).pose, Wake);
    assert_eq!(at(9.17, 7.).pose, Idle);
    assert_eq!(at(14., 7.).pose, Sleep);
    assert_eq!(at(14.02, 68.).pose, Wake);
    assert_eq!(at(14.25, 104.).pose, Wake);
    assert!(at(14.29, 112.).pose.is_gait());
    let mut p = Trace::nap(0.);
    p.step(0., 0., 0., 0);
    for i in 1..=90 { assert_ne!(p.step(i as f64, 0., 0., 0).pose, Sleep) }
}

#[test]
fn grooming_is_timed_and_interruptible() {
    for fps in [15, 30, 60, 120] {
        let mut p = Trace::nap(15.);
        for i in 0..=fps * 15 {
            let t = i as f64 / fps as f64;
            let m = p.step(t, if t > 3. { if i % 2 == 0 { 2. } else { -2. } } else { 0. }, 0., 0);
            if t < 2.8 { assert_ne!(m.pose, Pose::Groom) }
            else if t < 12.4 {
                assert!(m.pose == Pose::Groom && (m.time - (t - 2.8)).abs() < 1e-8, "{fps} at {t}: {:?}", m.pose);
                if m.time > 0.55 { assert!((m.yaw + Pose::GROOM_YAW).abs() < 0.003) }
            } else if t < 12.9 { assert_eq!(m.pose, Pose::Sit) }
            else if t < 15. { assert_eq!(m.pose, Pose::Lie) } else { assert_eq!(m.pose, Pose::Sleep) }
        }
    }
    let mut p = Trace::nap(0.);
    p.step(0., 0., 0., 0);
    p.step(3., 0., 0., 0);
    assert_eq!(p.step(9.5, 0., 0., 0).pose, Pose::Groom);
    assert_ne!(p.step(9.51, 25., 0., 0).pose, Pose::Groom);
    for i in 1..=534 { assert_ne!(p.step(9.51 + i as f64 / 10., 25., 0., 0).pose, Pose::Groom) }
    let again = p.step(63.1, 25., 0., 0);
    assert!(again.pose == Pose::Groom && again.time == 0.);

    let mut n = Trace::nap(AUTOMATIC_NAP);
    for i in 0..=120 { n.step(i as f64 / 60., 0., 0., 0); }
    assert_eq!(n.s().pose, Pose::Groom);
    assert_ne!(n.step(2.02, 10., 0., 0).pose, Pose::Groom);
    let mut attempts = 0;
    for i in 122..=1080 {
        let before = n.s().pose;
        let m = n.step(i as f64 / 60., 10., 0., 0);
        if m.pose == Pose::Groom && before != Pose::Groom { attempts += 1 }
    }
    assert!(attempts == 1 && n.s().pose == Pose::Sleep);
    let mut starts = vec![];
    for i in 1081..=60 * 148 {
        let t = i as f64 / 60.;
        let x = [19., 42., 84., 126.].iter().filter(|&&c| t >= c).count() as f64;
        let before = n.s().pose;
        let m = n.step(t, 10. + x * 80., 0., 0);
        if m.pose == Pose::Groom && before != Pose::Groom { starts.push(m.time) }
    }
    assert_eq!(starts, [2.24, 5.94, 4.01]);
}

#[test]
fn gait_matches_ground_speed() {
    for fps in [30, 45, 60, 120] {
        let hz = fps as f64;
        for size in [48., 78., 128.] {
            for (base, want) in [(12., Pose::Creep), (48., Pose::Walk), (80., Pose::Trot), (240., Pose::Run), (1150., Pose::Sprint)] {
                let v = base * f64::sqrt(size / 78.);
                for dir in 0..8 {
                    let mut p = Trace::new();
                    p.size = size;
                    let yaw = dir as f64 * PI / 4.;
                    let (mut cells, mut lift) = (HashSet::new(), 0f64);
                    for j in 0..=fps * 3 {
                        let t = j as f64 / hz;
                        let m = p.step(t, v * t * yaw.sin(), -v * t * yaw.cos(), 0);
                        if t < 1.4 { continue }
                        assert_eq!(m.pose, want, "{fps} {size} {dir} {t}");
                        assert!((m.yaw - yaw).cos() > 0.99, "heading {} vs {yaw}", m.yaw);
                        assert!(p.s().velocity.len() <= max_speed(size) + 1e-5);
                        cells.insert((m.pose.progress(m.time) * 10.) as i32);
                        lift = lift.max(m.lift);
                    }
                    assert!(cells.len() >= 5);
                    if want == Pose::Sprint { assert!(lift > 0.34) }
                }
            }
        }
    }
}

#[test]
fn clicks_queue_and_shakes_register() {
    use Pose::*;
    let mut p = Trace::new();
    p.step(0., 0., 0., 0);
    p.cat.trigger(Left, 0.01, 0.01, None);
    assert_eq!(p.step(0.35, 0., 0., 0).pose, Left);
    assert_eq!(p.step(0.37, 0., 0., 0).pose, Idle);
    assert_eq!(p.step(1., 0., 0., 2).pose, Right);
    let held = p.step(2., 0., 0., 2);
    assert!(held.pose == Right && held.time > 0.15 && held.time < 0.26);
    assert_eq!(p.step(2.01, 0., 0., 0).pose, Idle);
    assert_eq!(p.step(3., 0., 0., 1).pose, Left);
    assert_eq!(p.step(3.05, 20., 0., 1).pose, Yarn);
    assert_eq!(p.step(3.19, 48., 0., 3).pose, Both);
    assert_eq!(p.step(3.90, 48., 0., 4).pose, Both);
    for fps in [30usize, 60, 120] {
        for hard in [true, false] {
            let mut q = Trace::new();
            q.step(0., 0., 0., 0);
            let width = if hard { 140. } else { 17. };
            let step = if hard { 2.max(fps / 12) } else { fps / 5 };
            for i in 1..=step * 4 {
                let k = (i % (step * 2)) as f64 - step as f64;
                q.step(i as f64 / fps as f64, width * (step as f64 - k.abs()) / step as f64, 0., 0);
            }
            assert_eq!(q.s().pose, if hard { Dizzy } else { Purr }, "hard {hard} at {fps}");
        }
    }
    for pose in Pose::ALL {
        let mut q = Trace::new();
        q.step(0., 0., 0., 0);
        q.cat.trigger(pose, 0.8, pose.seconds(), None);
        assert_eq!(q.step(0.81, 0., 0., 0).pose, pose);
        assert_eq!(q.step(0.8 + pose.seconds() * 0.9, 0., 0., 0).pose, pose);
    }
}

#[test]
fn scrolling_only_moves_the_head() {
    for fps in [30, 60, 120] {
        let hz = fps as f64;
        for axis in 0..2 {
            for sign in [-1f64, 1.] {
                for speed in [24., 1800.] {
                    let mut p = Trace::new();
                    p.step(0., 0., 0., 0);
                    let origin = p.s().position;
                    let (mut reaches, mut up) = (0, false);
                    for i in 1..=(2.75 * hz).ceil() as usize {
                        let t = i as f64 / hz;
                        let d = sign * speed / hz;
                        if i <= 2 * fps { p.cat.scroll(if axis == 0 { pt(d, 0.) } else { pt(0., d) }, t) }
                        let m = p.step(t, 0., 0., 0);
                        assert!(m.pose == Pose::Idle && p.s().position == origin);
                        if t > 0.3 && t <= 2. { assert!(m.scroll[axis] * sign as f32 > 0.) }
                        let now = m.scroll[2] > 0.1;
                        if now && !up { reaches += 1 }
                        up = now;
                    }
                    assert_eq!(reaches, (speed > 1000.) as i32, "{speed} at {fps}");
                    assert!(p.s().state == State::Resting);
                }
            }
        }
    }
}

#[test]
fn stays_in_bounds_and_tires() {
    let mut p = Trace::new();
    p.screen = rect(0., 0., 1200., 900.);
    p.size = 100.;
    let corner = p.step(0., 1200., 0., 0);
    assert!(p.s().position == pt(1150., 50.) && corner.yaw == 0.68);
    p.screen = rect(-1900., -400., 1900., 1200.);
    p.step(2.61, -1000., -200., 0);
    assert_eq!(p.s().position, pt(-971., -230.));
    p.screen = rect(0., 0., 24., 40.);
    p.step(6., 0., 1., 0);
    assert_eq!(p.s().position, pt(12., 20.));

    let mut p = Trace::new();
    for i in 0..=480 { p.step(i as f64 / 60., i as f64 * 20., 0., 0); }
    assert!(p.s().state == State::Fatigued && p.s().stamina < 0.30 && p.s().pose == Pose::Trot);
    p.step(8. * 3600., 9600., 0., 0);
    assert!(p.s().stamina == 1. && !p.s().exhausted);
}

// ---- Clicks, tricks and lost pointers, with a companion position ----

fn trick(buttons: &[u32], want: Trick, fps: usize, spacing: f64, hold: f64, events: bool, polled: bool, interest: Interest) {
    let (hz, mut cat) = (fps as f64, Motion::default());
    let (mut starts, mut before, mut high) = (0, Trick::None, 0f64);
    let info = format!("{buttons:?} {want:?} {fps} events {events} polled {polled}");
    for f in 0..((buttons.len() as f64 * spacing + hold + 3.4) * hz) as usize {
        let now = f as f64 / hz;
        let mut mask = 0;
        for (i, &b) in buttons.iter().enumerate() {
            let start = ((0.40 + i as f64 * spacing) * hz).round() as usize;
            if f == start && events {
                if b == 1 { cat.click(pt(400., 400.), now) } else { cat.trigger(Pose::Right, now, 0.42, None) }
            }
            if polled && f >= start && f < start + (hold * hz).round() as usize { mask = b }
        }
        cat.update(&Input { now, mouse: pt(400., 400.), screen: rect(0., 0., 930., 820.), buttons: mask, nap_after: 0.,
                            companion_target: Some(pt(449., 358.)), interest, ..Default::default() });
        let m = cat.moment();
        if m.trick != Trick::None {
            assert_eq!(m.trick, want, "{info} at {now}");
            assert!(m.trick_phase >= high && m.trick_phase <= 1., "{info}");
            if before == Trick::None { starts += 1 }
            high = m.trick_phase;
        }
        before = m.trick;
    }
    assert!(starts == (want != Trick::None) as i32 && before == Trick::None, "{info}: {starts} starts");
}

#[test]
fn click_rhythms_play_tricks() {
    use Trick::*;
    for fps in [30, 60, 120] {
        for (e, p) in [(false, true), (true, false), (true, true)] {
            let play = |b: &[u32], want| trick(b, want, fps, 0.16, 0.071, e, p, Interest::Plain);
            play(&[1], None);
            play(&[1, 1], None);
            play(&[1, 1, 1], Knead);
            play(&[2, 2, 2], Peek);
            play(&[1, 1, 1, 2], CatchAir);
            play(&[2, 2, 1], CatchAir);
            play(&[1, 2, 1], None);
            play(&[1, 2, 1, 2], Dance);
            trick(&[1; 6], Flop, fps, 0.10, 0.045, e, p, Interest::Plain);
            trick(&[2; 3], None, fps, 0.48, 0.071, e, p, Interest::Plain);
        }
        trick(&[1], Bounce, fps, 0.16, 0.76, false, true, Interest::Plain);
        trick(&[3], Hug, fps, 0.16, 0.14, false, true, Interest::Plain);
        trick(&[1; 3], None, fps, 0.16, 0.071, true, true, Interest::Text);
    }
}

struct Track { cat: Motion, space: mona::space::CompanionSpace, time: f64, hz: f64, size: f64 }
impl Track {
    fn ready(fps: usize, size: f64) -> Self {
        let mut t = Track { cat: Motion::default(), space: Default::default(), time: 0., hz: fps as f64, size };
        for _ in 0..fps { t.go(HOME, 0); }
        t
    }
    fn go(&mut self, p: Point, buttons: u32) -> Moment {
        let screen = rect(0., 0., 1400., 970.);
        let goal = self.space.destination(p, screen, self.size, None);
        let old = self.cat.snapshot();
        self.cat.update(&Input { now: self.time, mouse: p, screen, size: self.size, buttons, nap_after: 0.,
                                 companion_target: Some(goal), ..Default::default() });
        let (s, m) = (self.cat.snapshot(), self.cat.moment().clone());
        if m.hunt == Hunt::Pouncing && old.hunt != Hunt::Pouncing { self.space.approach(old.position, s.last_seen.unwrap_or(p)) }
        if old.position != Point::ZERO {
            assert!(s.velocity.len() <= max_speed(self.size) + 0.001);
            assert!(distance(s.velocity, old.velocity) * self.hz <= max_acceleration(self.size) + 1., "acceleration at {}", self.time);
        }
        self.time += 1. / self.hz;
        m
    }
}
const HOME: Point = pt(550., 450.);
const BEHIND: Point = pt(975., 620.);
const FRONT: Point = pt(265., 325.);

#[test]
fn searches_for_a_lost_pointer_and_pounces() {
    for fps in [30, 60, 120] {
        for size in [42., 78., 128.] {
            let mut t = Track::ready(fps, size);
            let before = t.cat.snapshot().position;
            let mut states = HashSet::new();
            for _ in 0..fps * 6 {
                let m = t.go(BEHIND, 0);
                if m.hunt.looking() { assert!(t.cat.snapshot().position == before && t.cat.snapshot().last_seen == Some(HOME)) }
                states.insert(format!("{:?}", m.hunt));
            }
            assert_eq!(states.len(), 4, "{states:?}");
            assert!(distance(t.cat.snapshot().position, BEHIND) < size + 4.);

            let mut t = Track::ready(fps, size);
            for _ in 0..fps / 4 { t.go(BEHIND, 0); }
            t.cat.click(FRONT, t.time);
            let mut peak = -1f32;
            for i in 0..fps * 3 {
                let m = t.go(FRONT, 0);
                if i == 0 { assert!(m.hunt == Hunt::Pouncing && m.pounce == 0.) }
                if m.hunt == Hunt::Pouncing {
                    assert!(m.pounce > peak && m.pose == Pose::Both);
                    peak = m.pounce;
                    if peak < 0.14 { assert_eq!(t.cat.snapshot().position, before) }
                    if peak > 0.70 { assert!(t.cat.snapshot().position.x < before.x - size * 0.3) }
                }
            }
            assert!(peak > 0.90 && t.cat.snapshot().hunt == Hunt::Tracking);

            let mut near = Track::ready(fps, size);
            near.cat.click(HOME, near.time);
            let tap = near.go(HOME, 0);
            assert!(tap.pose == Pose::Left && tap.pounce < 0.);
        }
    }
}
