//! Small geometry types. The simulation works in points with the Y axis up,
//! as the original does. Only the desktop layer converts to Win32 pixels.
use std::ops::{Add, AddAssign, Index, IndexMut, Mul, MulAssign, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
pub const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}
impl Point {
    pub const ZERO: Point = pt(0.0, 0.0);
    pub fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dot(self, o: Point) -> f64 {
        self.x * o.x + self.y * o.y
    }
}
impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        pt(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        pt(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, k: f64) -> Point {
        pt(self.x * k, self.y * k)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
pub const fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn max_x(&self) -> f64 {
        self.x + self.w
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.h
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn inset(&self, dx: f64, dy: f64) -> Rect {
        rect(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    /// The area a body of this size may occupy with its center.
    pub fn room(&self, size: f64) -> Rect {
        self.inset(size.min(self.w) / 2.0, size.min(self.h) / 2.0)
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.max_x() && p.y >= self.y && p.y < self.max_y()
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.max_x() && o.x < self.max_x() && self.y < o.max_y() && o.y < self.max_y()
    }
    pub fn clamp(&self, p: Point) -> Point {
        pt(bound(p.x, self.x, self.max_x()), bound(p.y, self.y, self.max_y()))
    }
}

/// Like `clamp`, but never panics on an inverted range.
pub fn bound(v: f64, a: f64, b: f64) -> f64 {
    b.min(a.max(v))
}
pub fn unit(v: f64) -> f64 {
    bound(v, 0.0, 1.0)
}
pub fn smooth(t: f64) -> f64 {
    let u = unit(t);
    u * u * (3.0 - 2.0 * u)
}
/// Wrap to -pi...pi.
pub fn angle(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}
pub fn distance(p: Point, q: Point) -> f64 {
    (q.x - p.x).hypot(q.y - p.y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V<const N: usize>(pub [f32; N]);
pub type V3 = V<3>;
pub type V4 = V<4>;
pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V([x, y, z])
}
pub const fn v4(x: f32, y: f32, z: f32, w: f32) -> V4 {
    V([x, y, z, w])
}
impl<const N: usize> V<N> {
    pub const ZERO: Self = V([0.0; N]);
}
impl<const N: usize> Default for V<N> {
    fn default() -> Self {
        Self::ZERO
    }
}
impl<const N: usize> Index<usize> for V<N> {
    type Output = f32;
    fn index(&self, i: usize) -> &f32 {
        &self.0[i]
    }
}
impl<const N: usize> IndexMut<usize> for V<N> {
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        &mut self.0[i]
    }
}
impl<const N: usize> Add for V<N> {
    type Output = Self;
    fn add(mut self, o: Self) -> Self {
        self += o;
        self
    }
}
impl<const N: usize> Sub for V<N> {
    type Output = Self;
    fn sub(mut self, o: Self) -> Self {
        for i in 0..N {
            self.0[i] -= o.0[i]
        }
        self
    }
}
impl<const N: usize> Mul<f32> for V<N> {
    type Output = Self;
    fn mul(mut self, k: f32) -> Self {
        self *= k;
        self
    }
}
impl<const N: usize> AddAssign for V<N> {
    fn add_assign(&mut self, o: Self) {
        for i in 0..N {
            self.0[i] += o.0[i]
        }
    }
}
impl<const N: usize> MulAssign<f32> for V<N> {
    fn mul_assign(&mut self, k: f32) {
        for i in 0..N {
            self.0[i] *= k
        }
    }
}
