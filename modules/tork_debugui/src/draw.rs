//! CPU draw list: the output of a UI frame. Widgets append primitives;
//! a renderer backend (queued — see README) walks the list and turns it
//! into GPU triangles/text. Keeping this layer renderer-agnostic is the
//! same split Dear ImGui uses (draw data vs. backend), reimplemented
//! here in TorkEngine's own types.
//!
//! Clipping: a clip stack is intersected as it is pushed. Every command
//! stores the effective clip rect so the backend can set a scissor;
//! primitives fully outside the clip are culled here on the CPU.

use crate::geometry::{measure_text, Color, Rect, Vec2};

#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    FilledRect { rect: Rect, color: Color, rounding: f32 },
    RectOutline { rect: Rect, color: Color, thickness: f32, rounding: f32 },
    Line { from: Vec2, to: Vec2, color: Color, thickness: f32 },
    Polyline { points: Vec<Vec2>, color: Color, thickness: f32, closed: bool },
    TriangleFilled { a: Vec2, b: Vec2, c: Vec2, color: Color },
    CircleFilled { center: Vec2, radius: f32, color: Color },
    CircleOutline { center: Vec2, radius: f32, color: Color, thickness: f32 },
    Text { pos: Vec2, text: String, color: Color, font_size: f32 },
}

impl Primitive {
    /// Conservative screen bounds, used for clip culling.
    pub fn bounds(&self) -> Rect {
        match self {
            Primitive::FilledRect { rect, .. } | Primitive::RectOutline { rect, .. } => *rect,
            Primitive::Line { from, to, thickness, .. } => {
                Rect::new(from.min(*to), from.max(*to)).expand(thickness * 0.5)
            }
            Primitive::Polyline { points, thickness, .. } => {
                let mut min = Vec2::new(f32::MAX, f32::MAX);
                let mut max = Vec2::new(f32::MIN, f32::MIN);
                for p in points {
                    min = min.min(*p);
                    max = max.max(*p);
                }
                if points.is_empty() {
                    Rect::new(Vec2::ZERO, Vec2::ZERO)
                } else {
                    Rect::new(min, max).expand(thickness * 0.5)
                }
            }
            Primitive::TriangleFilled { a, b, c, .. } => {
                Rect::new(a.min(*b).min(*c), a.max(*b).max(*c))
            }
            Primitive::CircleFilled { center, radius, .. }
            | Primitive::CircleOutline { center, radius, .. } => {
                Rect::new(*center, *center).expand(*radius)
            }
            Primitive::Text { pos, text, font_size, .. } => {
                Rect::from_pos_size(*pos, measure_text(text, *font_size))
            }
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Primitive::FilledRect { .. } => "filled_rect",
            Primitive::RectOutline { .. } => "rect_outline",
            Primitive::Line { .. } => "line",
            Primitive::Polyline { .. } => "polyline",
            Primitive::TriangleFilled { .. } => "triangle",
            Primitive::CircleFilled { .. } => "circle_filled",
            Primitive::CircleOutline { .. } => "circle_outline",
            Primitive::Text { .. } => "text",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawCmd {
    pub clip: Rect,
    pub primitive: Primitive,
}

#[derive(Clone, Debug)]
pub struct DrawList {
    cmds: Vec<DrawCmd>,
    clip_stack: Vec<Rect>,
    display_rect: Rect,
}

impl Default for DrawList {
    fn default() -> Self {
        DrawList::new(Vec2::new(1280.0, 720.0))
    }
}

impl DrawList {
    pub fn new(display_size: Vec2) -> Self {
        let display_rect = Rect::from_pos_size(Vec2::ZERO, display_size);
        DrawList { cmds: Vec::new(), clip_stack: vec![display_rect], display_rect }
    }

    pub fn clear(&mut self, display_size: Vec2) {
        self.cmds.clear();
        self.display_rect = Rect::from_pos_size(Vec2::ZERO, display_size);
        self.clip_stack.clear();
        self.clip_stack.push(self.display_rect);
    }

    pub fn current_clip(&self) -> Rect {
        *self.clip_stack.last().unwrap_or(&self.display_rect)
    }

    /// Push a clip rect, intersected with the current one. Returns the
    /// effective clip. An empty intersection yields a zero-area clip
    /// that culls everything until popped.
    pub fn push_clip(&mut self, rect: Rect) -> Rect {
        let effective = self
            .current_clip()
            .intersect(rect)
            .unwrap_or(Rect::new(Vec2::ZERO, Vec2::ZERO));
        self.clip_stack.push(effective);
        effective
    }

    pub fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    pub fn clip_depth(&self) -> usize {
        self.clip_stack.len()
    }

    fn push(&mut self, primitive: Primitive) {
        let clip = self.current_clip();
        if clip.width() <= 0.0 || clip.height() <= 0.0 {
            return;
        }
        if !primitive.bounds().intersects(clip) {
            return; // fully clipped: culled on CPU
        }
        self.cmds.push(DrawCmd { clip, primitive });
    }

    pub fn filled_rect(&mut self, rect: Rect, color: Color, rounding: f32) {
        if rect.width() > 0.0 && rect.height() > 0.0 && color.a > 0 {
            self.push(Primitive::FilledRect { rect, color, rounding });
        }
    }
    pub fn rect_outline(&mut self, rect: Rect, color: Color, thickness: f32, rounding: f32) {
        if color.a > 0 {
            self.push(Primitive::RectOutline { rect, color, thickness, rounding });
        }
    }
    pub fn line(&mut self, from: Vec2, to: Vec2, color: Color, thickness: f32) {
        if color.a > 0 {
            self.push(Primitive::Line { from, to, color, thickness });
        }
    }
    pub fn polyline(&mut self, points: Vec<Vec2>, color: Color, thickness: f32, closed: bool) {
        if points.len() >= 2 && color.a > 0 {
            self.push(Primitive::Polyline { points, color, thickness, closed });
        }
    }
    pub fn triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        if color.a > 0 {
            self.push(Primitive::TriangleFilled { a, b, c, color });
        }
    }
    pub fn circle_filled(&mut self, center: Vec2, radius: f32, color: Color) {
        if radius > 0.0 && color.a > 0 {
            self.push(Primitive::CircleFilled { center, radius, color });
        }
    }
    pub fn circle_outline(&mut self, center: Vec2, radius: f32, color: Color, thickness: f32) {
        if radius > 0.0 && color.a > 0 {
            self.push(Primitive::CircleOutline { center, radius, color, thickness });
        }
    }
    pub fn text(&mut self, pos: Vec2, text: impl Into<String>, color: Color, font_size: f32) {
        let text = text.into();
        if !text.is_empty() && color.a > 0 {
            self.push(Primitive::Text { pos, text, color, font_size });
        }
    }

    pub fn cmds(&self) -> &[DrawCmd] {
        &self.cmds
    }
    pub fn len(&self) -> usize {
        self.cmds.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }
    pub fn count_kind(&self, kind: &str) -> usize {
        self.cmds.iter().filter(|c| c.primitive.kind_name() == kind).count()
    }
    /// All text strings in draw order (handy for tests and headless dumps).
    pub fn texts(&self) -> Vec<&str> {
        self.cmds
            .iter()
            .filter_map(|c| match &c.primitive {
                Primitive::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_culls_and_intersects() {
        let mut dl = DrawList::new(Vec2::new(800.0, 600.0));
        dl.filled_rect(
            Rect::from_pos_size(Vec2::new(900.0, 0.0), Vec2::new(50.0, 50.0)),
            Color::WHITE,
            0.0,
        );
        assert!(dl.is_empty(), "off-screen rect culled");

        let eff = dl.push_clip(Rect::from_pos_size(Vec2::new(100.0, 100.0), Vec2::new(50.0, 50.0)));
        assert_eq!(eff.min, Vec2::new(100.0, 100.0));
        // Partially inside: kept, with the clip stored for the backend.
        dl.filled_rect(
            Rect::from_pos_size(Vec2::new(140.0, 140.0), Vec2::new(50.0, 50.0)),
            Color::WHITE,
            0.0,
        );
        assert_eq!(dl.len(), 1);
        assert_eq!(dl.cmds()[0].clip, eff);
        // Fully outside the pushed clip: culled.
        dl.text(Vec2::new(0.0, 0.0), "hidden", Color::WHITE, 14.0);
        assert_eq!(dl.len(), 1);
        dl.pop_clip();
        dl.text(Vec2::new(0.0, 0.0), "shown", Color::WHITE, 14.0);
        assert_eq!(dl.texts(), vec!["shown"]);
    }

    #[test]
    fn empty_clip_culls_everything_until_popped() {
        let mut dl = DrawList::new(Vec2::new(100.0, 100.0));
        dl.push_clip(Rect::from_pos_size(Vec2::new(500.0, 500.0), Vec2::new(10.0, 10.0)));
        dl.filled_rect(Rect::from_pos_size(Vec2::ZERO, Vec2::new(50.0, 50.0)), Color::WHITE, 0.0);
        assert!(dl.is_empty());
        dl.pop_clip();
        dl.filled_rect(Rect::from_pos_size(Vec2::ZERO, Vec2::new(50.0, 50.0)), Color::WHITE, 0.0);
        assert_eq!(dl.len(), 1);
        // Popping the root clip is a no-op, not a panic.
        dl.pop_clip();
        dl.pop_clip();
        assert_eq!(dl.clip_depth(), 1);
    }
}
