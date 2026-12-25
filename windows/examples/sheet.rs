//! Render every clip, trick and a few reactions to a contact sheet.
//! cargo run --release --example sheet -- sheet.png [side]
use mona::{bed::Bed, geom::*, gpu::Gpu, paint, pose::*};
use tiny_skia::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let side: u32 = args.get(2).map_or(150, |s| s.parse().unwrap());
    let mut gpu = Gpu::new().expect("no Direct3D 11 device");
    println!("{:?}", gpu.name());
    let mut rows: Vec<Vec<Moment>> = vec![];
    for pose in Pose::ALL {
        let yaw = if pose.is_gait() { 1.1 } else if pose == Pose::Groom { -Pose::GROOM_YAW } else { -0.45 };
        rows.push([0.05, 0.3, 0.45, 0.6, 0.85].map(|t| Moment::new(pose, t * pose.seconds(), yaw)).into());
    }
    for trick in Trick::ALL {
        rows.push([0.1, 0.3, 0.45, 0.6, 0.8].map(|t| Moment { trick, trick_phase: t, ..Moment::new(trick.base(), t, -0.2) }).into());
    }
    rows.push([0.1, 0.3, 0.45, 0.6, 0.8].map(|t| Moment { pounce: t, ..Moment::new(Pose::Both, 0.0, 1.0) }).into());
    rows.push([0.1, 0.3, 0.45, 0.6, 0.8].map(|t| Moment { edge_leap: t, ..Moment::new(Pose::Idle, 0.0, -1.57) }).into());
    let e = |face, body, detail| Moment { expression: Expression { face, body, detail }, ..Moment::new(Pose::Sit, 0.4, -0.3) };
    rows.push(vec![e(v4(0.9, 0.6, 0.5, 0.9), V4::ZERO, V4::ZERO), e(V4::ZERO, v4(0.9, 0., 0., 0.8), V4::ZERO),
                   e(V4::ZERO, v4(0., 1., 0.4, 0.), V4::ZERO), e(V4::ZERO, V4::ZERO, v4(0., 0.95, 0.3, 0.)), e(V4::ZERO, V4::ZERO, v4(0., 0., 0., 1.))]);
    let i = |interest, confusion| Moment { interest, emphasis: 0.9, confusion, ..Moment::new(Pose::Sit, 0.4, 0.3) };
    rows.push(vec![i(Interest::Close, 0.), i(Interest::Zoom, 0.), i(Interest::Minimize, 0.), i(Interest::Forbidden, 0.),
                   Moment { confusion: 0.9, ..Moment::new(Pose::Idle, 0.4, 0.3) }]);
    let columns = 4;
    let deep = rows.len().div_ceil(columns) as u32;
    let mut sheet = Pixmap::new(side * 5 * columns as u32, side * (deep + 1)).unwrap();
    sheet.fill(Color::from_rgba8(150, 172, 190, 255));
    let start = std::time::Instant::now();
    let mut count = 0;
    for (r, row) in rows.iter().enumerate() {
        for (c, m) in row.iter().enumerate() {
            let mut cell = Pixmap::new(side, side).unwrap();
            paint::draw(&mut gpu, &mut cell, m, &paint::Placement { side, x: 0, y: 0, scale: side as f32 / 78.0 }).unwrap();
            count += 1;
            let (x, y) = ((r % columns * 5 + c) as u32 * side, (r / columns) as u32 * side);
            sheet.draw_pixmap(x as i32, y as i32, cell.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }
    println!("{:.2} ms per frame", start.elapsed().as_secs_f64() * 1000.0 / count as f64);
    let bed = Bed::new(side);
    for (k, m) in [None, Some(Moment::new(Pose::Sleep, 0.3, 0.45)), Some(Moment::new(Pose::Lie, 1.2, -0.45))].into_iter().enumerate() {
        let mut cell = Pixmap::new(side, side).unwrap();
        bed.draw(&mut cell, false, 0, 0);
        if let Some(m) = m { paint::draw(&mut gpu, &mut cell, &m, &paint::Placement { side, x: 0, y: 0, scale: side as f32 / 78.0 }).unwrap(); }
        bed.draw(&mut cell, true, 0, 0);
        sheet.draw_pixmap((k as u32 * side) as i32, (deep * side) as i32, cell.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.save_png(&args[1]).unwrap();
}
