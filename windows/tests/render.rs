//! Needs a Direct3D 11 device. The software rasteriser counts.
use mona::{bed::Bed, geom::*, gpu::Gpu, paint, pose::*, touch::TouchLandmarks};
use tiny_skia::Pixmap;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

fn coverage(rgba: &[u8]) -> f64 { rgba.chunks(4).filter(|p| p[3] > 128).count() as f64 / (rgba.len() / 4) as f64 }

fn check(mut gpu: Gpu) {
    let mut moments: Vec<Moment> = Pose::ALL.iter().flat_map(|&p| [0.2, 0.7].map(|t| Moment::new(p, t * p.seconds(), 0.6))).collect();
    moments.extend(Trick::ALL.map(|trick| Moment { trick, trick_phase: 0.5, ..Moment::new(trick.base(), 0.5, 0.2) }));
    moments.push(Moment { pounce: 0.4, ..Moment::new(Pose::Both, 0.0, 1.0) });
    moments.push(Moment { edge_leap: 0.4, ..Moment::new(Pose::Idle, 0.0, 1.0) });
    // An interrupted blend, with as many layers as the controller keeps.
    let source = vec![PoseSample::new(&moments[5]); 7];
    moments.push(Moment { source, blend: 0.5, previous: Some(Pose::Run), ..Moment::new(Pose::Sit, 0.5, 0.0) });
    for m in &moments {
        let f = gpu.render(m, 96, 1).unwrap();
        assert!((0.08..0.45).contains(&coverage(&f.rgba)), "{:?} {:?}: {}", m.pose, m.trick, coverage(&f.rgba));
        // Nothing touches the frame, so no silhouette is cut off.
        let edge = (0..96).flat_map(|i| [i, 95 * 96 + i, i * 96, i * 96 + 95]).map(|i| f.rgba[i * 4 + 3]).max().unwrap();
        assert!(edge < 40, "{:?} {:?} reaches the edge", m.pose, m.trick);
        assert!(f.joints.iter().all(|j| j.0.iter().all(|v| v.is_finite())) && TouchLandmarks::new(&f.joints).is_some());
    }
}

#[test]
fn every_pose_renders_whole() { check(Gpu::new().unwrap()) }

#[test]
fn software_fallback_renders_too() { check(Gpu::with_driver(D3D_DRIVER_TYPE_WARP).unwrap()) }

#[test]
fn the_pointer_stays_clear_and_colours_stay_premultiplied() {
    let mut map = Pixmap::new(156, 156).unwrap();
    let bed = Bed::new(156);
    bed.draw(&mut map, false, 0, 0);
    paint::draw(&mut Gpu::new().unwrap(), &mut map, &Moment::new(Pose::Meow, 0.5, 0.0), &paint::Placement { side: 156, x: 0, y: 0, scale: 2.0 }).unwrap();
    bed.draw(&mut map, true, 0, 0);
    paint::protect(&mut map, pt(39.0, 50.0), 78.0, 2.0, 0.0);
    for (i, p) in map.data().chunks(4).enumerate() {
        assert!(p[..3].iter().all(|&c| c <= p[3]), "pixel {i}: {p:?}");
        let d = ((i % 156) as f64 / 2.0 - 39.0).hypot((i / 156) as f64 / 2.0 - 50.0);
        if d < 19.0 { assert_eq!(p[3], 0) }
    }
}
