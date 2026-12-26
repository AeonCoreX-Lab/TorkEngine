//! Small 2D geometry and colour types shared by the draw list and widgets.
//! Screen space: origin top-left, +x right, +y down, units are pixels.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
    pub fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn distance(self, other: Vec2) -> f32 {
        (self - other).length()
    }
    pub fn min(self, other: Vec2) -> Vec2 {
        Vec2::new(self.x.min(other.x), self.y.min(other.y))
    }
    pub fn max(self, other: Vec2) -> Vec2 {
        Vec2::new(self.x.max(other.x), self.y.max(other.y))
    }
    pub fn clamp(self, lo: Vec2, hi: Vec2) -> Vec2 {
        Vec2::new(self.x.clamp(lo.x, hi.x), self.y.clamp(lo.y, hi.y))
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x + rhs.x, self.y + rhs.y)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x - rhs.x, self.y - rhs.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Rect { min, max }
    }
    pub fn from_pos_size(pos: Vec2, size: Vec2) -> Self {
        Rect { min: pos, max: pos + size }
    }
    pub fn width(self) -> f32 {
        (self.max.x - self.min.x).max(0.0)
    }
    pub fn height(self) -> f32 {
        (self.max.y - self.min.y).max(0.0)
    }
    pub fn size(self) -> Vec2 {
        Vec2::new(self.width(), self.height())
    }
    pub fn center(self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y
    }
    pub fn intersects(self, other: Rect) -> bool {
        self.min.x < other.max.x
            && other.min.x < self.max.x
            && self.min.y < other.max.y
            && other.min.y < self.max.y
    }
    /// Intersection, or `None` when the rects do not overlap (empty clip).
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let r = Rect::new(self.min.max(other.min), self.max.min(other.max));
        if r.max.x > r.min.x && r.max.y > r.min.y {
            Some(r)
        } else {
            None
        }
    }
    pub fn expand(self, amount: f32) -> Rect {
        Rect::new(
            self.min - Vec2::new(amount, amount),
            self.max + Vec2::new(amount, amount),
        )
    }
    pub fn translate(self, delta: Vec2) -> Rect {
        Rect::new(self.min + delta, self.max + delta)
    }
}

/// 8-bit RGBA colour. The renderer backend decides the final encoding;
/// values here are plain sRGB bytes, alpha 255 = opaque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color { r, g, b, a }
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color { r, g, b, a: 255 }
    }
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const TRANSPARENT: Color = Color::rgba(0, 0, 0, 0);

    pub fn with_alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }
    /// Linear blend in byte space (good enough for debug UI states).
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color::rgba(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            mix(self.a, other.a),
        )
    }
    pub fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

/// Deterministic text measurement used for layout. There is no font in
/// this crate yet (GPU/text backend is queued), so width is a fixed
/// fraction of the font size per character. A real backend must use the
/// same measure or layout will shift — see README honest limits.
pub fn measure_text(text: &str, font_size: f32) -> Vec2 {
    let mut max_w = 0.0f32;
    let mut lines = 1usize;
    for line in text.split('\n') {
        let w = line.chars().count() as f32 * font_size * 0.5;
        if w > max_w {
            max_w = w;
        }
    }
    lines += text.matches('\n').count();
    Vec2::new(max_w, lines as f32 * font_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_intersect_and_contains() {
        let a = Rect::from_pos_size(Vec2::new(0.0, 0.0), Vec2::new(100.0, 50.0));
        let b = Rect::from_pos_size(Vec2::new(50.0, 25.0), Vec2::new(100.0, 50.0));
        let i = a.intersect(b).unwrap();
        assert_eq!(i.min, Vec2::new(50.0, 25.0));
        assert_eq!(i.max, Vec2::new(100.0, 50.0));
        assert!(a.contains(Vec2::new(99.0, 49.0)));
        assert!(!a.contains(Vec2::new(100.0, 10.0)));
        let far = Rect::from_pos_size(Vec2::new(500.0, 0.0), Vec2::new(10.0, 10.0));
        assert!(a.intersect(far).is_none());
        assert!(!a.intersects(far));
    }

    #[test]
    fn measure_text_multiline() {
        let s = measure_text("abcd\nxy", 14.0);
        assert_eq!(s.x, 28.0);
        assert_eq!(s.y, 28.0);
    }

    #[test]
    fn color_lerp_endpoints() {
        assert_eq!(Color::BLACK.lerp(Color::WHITE, 0.0), Color::BLACK);
        assert_eq!(Color::BLACK.lerp(Color::WHITE, 1.0), Color::WHITE);
        assert_eq!(Color::BLACK.lerp(Color::WHITE, 2.0), Color::WHITE);
    }
}
