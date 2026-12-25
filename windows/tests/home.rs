//! Bed trips, personal space, companion position and display crossings.
use mona::crossing::*;
use mona::geom::*;
use mona::motion::*;
use mona::pose::*;
use mona::social::Intent;
use mona::space::CompanionSpace;
use std::f64::consts::PI;

struct Trace { hz: f64, bed: Option<Point>, auto: bool, screen: Rect, size: f64, nap: f64, cat: Motion, space: CompanionSpace, time: f64, goal: Point }
impl Trace {
    fn new(hz: usize, bed: Point, size: f64) -> Self {
        Trace { hz: hz as f64, bed: Some(bed), auto: true, screen: rect(-1600., 20., 1600., 980.), size, nap: 0.,
                cat: Motion::default(), space: Default::default(), time: 0., goal: Point::ZERO }
    }
    fn s(&self) -> Snapshot { self.cat.snapshot() }
    fn step(&mut self, p: Point, buttons: u32) -> Moment {
        let old = self.s();
        self.goal = self.space.destination(p, self.screen, self.size, None);
        let c = self.cat.update(&Input { now: self.time, mouse: p, screen: self.screen, size: self.size, buttons, nap_after: self.nap,
            companion_target: Some(self.goal), bed: self.bed, auto_rest: self.auto, ..Default::default() });
        let m = self.cat.moment().clone();
        if self.time > 0. {
            let travel = distance(old.position, c);
            assert!(travel <= max_speed(self.size) / self.hz + 1e-5, "jumped {travel} at {}", self.time);
            if self.s().den == Den::Returning { assert_eq!(m.pose, Pose::Walk) }
        }
        self.time += 1. / self.hz;
        m
    }
}
const HOME: Point = pt(-1180., 530.);

#[test]
fn walks_to_bed_sleeps_through_input_and_comes_back() {
    for hz in [30, 60, 120] {
        for bed in [pt(-1464., 142.), pt(-136., 142.)] {
            for size in [48., 78., 144.] {
                let mut t = Trace::new(hz, bed, size);
                t.auto = false;
                for _ in 0..hz { t.step(HOME, 0); }
                t.cat.rest();
                let mut path = vec![];
                for _ in 0..hz * 60 {
                    t.step(HOME, 0);
                    if path.last() != Some(&t.s().den) { path.push(t.s().den) }
                    if t.s().den == Den::Asleep { break }
                }
                assert_eq!(path, [Den::Returning, Den::Settling, Den::Asleep]);
                assert!(distance(t.s().position, bed) < 5.);
                for i in 0..hz * 3 {
                    let a = i as f64 * 2. * PI / hz as f64;
                    let p = pt(-800. + 190. * a.cos(), 510. + 190. * a.sin());
                    if i % hz == 0 { t.cat.click(p, t.time) }
                    if i % hz == 3 { t.cat.scroll(pt(0., 64.), t.time) }
                    let m = t.step(p, (i % hz < 3) as u32);
                    assert!(t.s().den == Den::Asleep && m.pose == Pose::Sleep);
                }
                t.cat.recall();
                for _ in 0..hz * 9 { t.step(HOME, 0); }
                assert!(t.s().den == Den::Away && distance(t.goal, t.s().position) < 8.);
            }
        }
    }
}

#[test]
fn a_tired_cat_goes_to_bed_by_herself() {
    for hz in [30, 60, 120] {
        let mut t = Trace::new(hz, pt(9340., 518.), 78.);
        t.screen = rect(0., 0., 16000., 1120.);
        let mut returned = false;
        for i in 0..=hz * 60 {
            t.step(pt((11600. - 780. * i as f64 / hz as f64).max(2240.), 560.), 0);
            if t.s().den == Den::Returning && !returned { assert!(t.s().exhausted && t.s().stamina < 0.25); returned = true }
            if t.s().den == Den::Asleep { break }
        }
        assert!(returned && t.s().den == Den::Asleep, "{hz}: {:?}", t.s());
    }
}

/// Walk the pointer onto her, keep petting, and check the whole arc from
/// curiosity to the walk back.
fn petting(hz: usize, pursue: bool) -> Vec<Intent> {
    let (screen, start, side) = (rect(0., 0., 1440., 900.), pt(460., 460.), 78.);
    let mix = |a: Point, b: Point, x: f64| a + (b - a) * smooth(x);
    let (mut cat, mut space, mut p) = (Motion::default(), CompanionSpace::default(), start);
    let (mut path, mut first, mut stopped): (Vec<Intent>, _, _) = (vec![], Point::ZERO, false);
    let (mut alone_at, mut end, mut rest, mut chased) = (f64::INFINITY, Point::ZERO, Point::ZERO, false);
    let mut returned = false;
    for tick in 0..=46 * hz {
        let t = tick as f64 / hz as f64;
        let intent = path.last().copied().unwrap_or(Intent::Follow);
        if t < 0.55 { first = cat.snapshot().position }
        else if !stopped && intent != Intent::Sidestep {
            let aim = pt(first.x - 0.095 * side + 0.13 * side * ((t - 1.2).max(0.) * 6.9).sin(), first.y + 0.20 * side);
            p = mix(start, aim, (t - 0.55) / 0.65);
        } else {
            stopped = true;
            if intent == Intent::Alone && !alone_at.is_finite() { (alone_at, end, rest) = (t, p, cat.snapshot().position) }
            chased |= intent == Intent::Flee;
            if alone_at.is_finite() && pursue && !chased { p = mix(end, pt(rest.x - 5., rest.y + 8.), (t - alone_at - 0.60) / 1.08) }
        }
        let goal = space.destination(p, screen, side, None);
        let c = cat.update(&Input { now: t, mouse: p, screen, companion_target: Some(goal), ..Default::default() });
        let s = cat.snapshot();
        if path.last() != Some(&s.intent) { path.push(s.intent) }
        if s.intent == Intent::Enjoy { assert_eq!(c, first, "moved during contact") }
        if s.intent.traveling() && s.intent != Intent::Flee { assert_eq!(cat.moment().pose, Pose::Walk) }
        returned |= s.intent == Intent::Invite;
        if returned && s.intent == Intent::Follow { break }
    }
    path
}

#[test]
fn petting_has_limits() {
    use Intent::*;
    for hz in [30, 60, 120] {
        assert_eq!(petting(hz, false), [Follow, Inspect, Enjoy, Warn, Sidestep, Alone, Watch, ReturnToOwner, Invite, Follow]);
        assert_eq!(petting(hz, true), [Follow, Inspect, Enjoy, Warn, Sidestep, Alone, Flee, Alone, Watch, ReturnToOwner, Invite, Follow]);
    }
}

#[test]
fn companion_position_is_continuous_and_clear_of_controls() {
    for side in [42., 78., 128.] {
        for d in [rect(-1432., 52., 1432., 899.), rect(0., -1047., 1680., 1024.)] {
            let mid = pt(d.mid_x(), d.mid_y());
            let p = CompanionSpace::default().destination(mid, d, side, None);
            assert!(p.x > mid.x && p.y < mid.y);
            for x in [d.x, d.mid_x(), d.max_x()] {
                for y in [d.y, d.mid_y(), d.max_y()] {
                    let button = rect(x - 35., y - 12., 70., 24.);
                    let g = CompanionSpace::default().destination(pt(x, y), d, side, Some(button));
                    assert!(!rect(g.x - side / 2., g.y - side / 2., side, side).intersects(&button));
                }
            }
            for i in 0..80 {
                let (v, u) = (i as f64 * PI / 40.).sin_cos();
                let range = (d.w / 2. / u).abs().min((d.h / 2. / v).abs());
                let (mut trial, mut prior) = (CompanionSpace::default(), mid);
                for j in 0..=range.ceil() as usize {
                    let k = range.min(j as f64);
                    let p = pt(mid.x + u * k, mid.y + v * k);
                    let g = trial.destination(p, d, side, None);
                    assert!((0.65..=0.84).contains(&(distance(p, g) / side)));
                    assert!(j == 0 || distance(g, prior) < 3.5, "{side} {i} {j}: {}", distance(g, prior));
                    prior = g;
                }
            }
        }
    }
}

#[test]
fn jumps_between_displays_without_leaving_either_window() {
    let size = 78.;
    let a = (rect(0., 0., 1440., 900.), rect(0., 40., 1440., 860.));
    for b in [rect(1440., 0., 1280., 900.), rect(-1280., 100., 1280., 800.), rect(100., 900., 1200., 800.), rect(100., -800., 1200., 800.)] {
        let b = (b, rect(b.x, b.y + 40., b.w, b.h - 40.));
        for hz in [30, 60, 120] {
            let (mut cat, mut space, mut trip) = (Motion::default(), CompanionSpace::default(), LocalCrossing::default());
            let (from, to) = (pt(720., 450.), pt(b.0.mid_x(), b.0.mid_y()));
            let mut crossed = 0;
            for i in 0..hz * 6 {
                let now = i as f64 / hz as f64;
                let p = from + (to - from) * smooth((now - 1.) / 0.3);
                let d = if a.0.contains(p) { a } else { b };
                let s = cat.snapshot();
                if let Some(f) = trip.step(now, p, d, size, s.position, &cat.moment().clone(), cat.carry()) {
                    crossed += 1;
                    let (panel, _) = viewport(&f, size);
                    assert!(panel.x >= f.screen.x && panel.max_x() <= f.screen.max_x() && panel.y >= f.screen.y && panel.max_y() <= f.screen.max_y());
                    cat.cross(f.clone(), now, p, f.visible, size);
                } else {
                    let goal = space.destination(p, d.1, size, None);
                    cat.update(&Input { now, mouse: p, screen: d.1, size, nap_after: 0., companion_target: Some(goal), ..Default::default() });
                }
            }
            assert!(crossed > hz / 2);
            assert!(distance(cat.snapshot().position, to) < 90., "{:?} {hz}: {:?}", b.0, cat.snapshot().position);
        }
    }
}
