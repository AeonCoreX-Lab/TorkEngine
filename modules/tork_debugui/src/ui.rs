//! Immediate-mode UI core: windows and widgets rebuilt every frame,
//! persistent state (window position/size/collapsed, tree open state,
//! active drag) keyed by ID. Output is a CPU [`DrawList`]; there is no
//! GPU backend in this crate yet.
//!
//! Frame flow:
//! ```ignore
//! ui.input.set_mouse(pos, left, right, middle);
//! ui.begin_frame();
//! if ui.begin_window("Debug", Vec2::new(16.0, 16.0), Vec2::new(320.0, 240.0)) {
//!     ui.text("hello");
//!     if ui.button("Respawn") { /* ... */ }
//!     ui.checkbox("God mode", &mut god);
//!     ui.slider_f32("Speed", &mut speed, 0.0, 10.0);
//! }
//! ui.end_window();
//! let draw_list = ui.end_frame(); // hand to renderer backend
//! ```

use crate::draw::DrawList;
use crate::geometry::{measure_text, Color, Rect, Vec2};
use crate::id::{hash_bytes, parse_label, Id, IdStack};
use crate::input::{InputState, MouseButton};
use crate::plot::{plot_points, SeriesHistory};
use crate::style::Style;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
struct WindowState {
    pos: Vec2,
    size: Vec2,
    collapsed: bool,
}

struct WindowFrame {
    rect: Rect,
    saved_cursor: Vec2,
    saved_indent: f32,
    saved_left: f32,
    saved_right: f32,
}

pub struct Ui {
    pub input: InputState,
    pub style: Style,
    draw: DrawList,
    ids: IdStack,
    windows: HashMap<Id, WindowState>,
    tree_open: HashMap<Id, bool>,
    active: Option<Id>,
    hot: Option<Id>,
    frame: u64,
    window_stack: Vec<WindowFrame>,
    window_rects: Vec<Rect>,
    next_window_pos: Option<Vec2>,
    next_window_size: Option<Vec2>,
    // Layout state for the current window (or the implicit overlay).
    cursor: Vec2,
    indent: f32,
    content_left: f32,
    content_right: f32,
    last_item: Rect,
    line_bottom: f32,
    same_line: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Ui::new()
    }
}

impl Ui {
    pub fn new() -> Self {
        Ui {
            input: InputState::default(),
            style: Style::default(),
            draw: DrawList::default(),
            ids: IdStack::new(),
            windows: HashMap::new(),
            tree_open: HashMap::new(),
            active: None,
            hot: None,
            frame: 0,
            window_stack: Vec::new(),
            window_rects: Vec::new(),
            next_window_pos: None,
            next_window_size: None,
            cursor: Vec2::new(8.0, 8.0),
            indent: 0.0,
            content_left: 8.0,
            content_right: 1272.0,
            last_item: Rect::new(Vec2::ZERO, Vec2::ZERO),
            line_bottom: 8.0,
            same_line: false,
        }
    }

    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.draw.clear(self.input.display_size);
        self.ids.clear();
        self.window_stack.clear();
        self.window_rects.clear();
        self.hot = None;
        self.cursor = Vec2::new(8.0, 8.0);
        self.indent = 0.0;
        self.content_left = 8.0;
        self.content_right = (self.input.display_size.x - 8.0).max(8.0);
        self.same_line = false;
        if !self.input.mouse_down(MouseButton::Left) {
            // Safety net: a missed release event must not wedge a drag.
            if self.input.mouse_released(MouseButton::Left) {
                // Widgets this frame still need `active` to see the
                // release, so only clear stale state next frame.
            }
        }
    }

    /// Finish the frame: clear input transients, return the draw list
    /// for the renderer backend.
    pub fn end_frame(&mut self) -> &DrawList {
        if self.input.mouse_released(MouseButton::Left) {
            self.active = None;
        }
        self.input.end_frame();
        &self.draw
    }

    pub fn draw_list(&self) -> &DrawList {
        &self.draw
    }
    /// Direct draw-list access for overlays (gizmo, collider wireframes)
    /// drawn alongside widgets in the same frame.
    pub fn draw_list_mut(&mut self) -> &mut DrawList {
        &mut self.draw
    }
    pub fn frame_count(&self) -> u64 {
        self.frame
    }
    pub fn active_id(&self) -> Option<Id> {
        self.active
    }
    pub fn hot_id(&self) -> Option<Id> {
        self.hot
    }
    /// True when the mouse is over a window or dragging a widget, so the
    /// game should not also consume the click. Note: overlapping-window
    /// occlusion for widget hit-testing is not implemented yet (widgets
    /// test their own rect only) — see README honest limits.
    pub fn want_capture_mouse(&self) -> bool {
        self.active.is_some()
            || self.window_rects.iter().any(|r| r.contains(self.input.mouse_pos))
    }
    /// No text field exists yet, so the keyboard is never captured.
    pub fn want_capture_keyboard(&self) -> bool {
        false
    }

    pub fn push_id(&mut self, label: &str) -> Id {
        self.ids.push(label)
    }
    pub fn push_id_int(&mut self, value: u64) -> Id {
        self.ids.push_int(value)
    }
    pub fn pop_id(&mut self) {
        self.ids.pop();
    }
    pub fn make_id(&self, label: &str) -> Id {
        self.ids.make_id(label)
    }

    // ---- layout -------------------------------------------------------

    fn allocate(&mut self, size: Vec2) -> Rect {
        let pos = if self.same_line {
            self.same_line = false;
            Vec2::new(self.last_item.max.x + self.style.item_spacing.x, self.last_item.min.y)
        } else {
            self.cursor
        };
        let rect = Rect::from_pos_size(pos, size);
        self.line_bottom = if rect.min.y >= self.line_bottom - 0.01 {
            rect.max.y
        } else {
            self.line_bottom.max(rect.max.y)
        };
        self.cursor = Vec2::new(
            self.content_left + self.indent,
            self.line_bottom + self.style.item_spacing.y,
        );
        self.last_item = rect;
        rect
    }

    pub fn available_width(&self) -> f32 {
        (self.content_right - self.cursor.x).max(0.0)
    }
    pub fn cursor_pos(&self) -> Vec2 {
        self.cursor
    }
    pub fn last_item_rect(&self) -> Rect {
        self.last_item
    }
    /// Next widget goes on the same line as the previous one.
    pub fn same_line(&mut self) {
        self.same_line = true;
    }
    pub fn indent(&mut self) {
        self.indent += self.style.indent_width;
        self.cursor.x = self.content_left + self.indent;
    }
    pub fn unindent(&mut self) {
        self.indent = (self.indent - self.style.indent_width).max(0.0);
        self.cursor.x = self.content_left + self.indent;
    }
    pub fn spacing(&mut self) {
        self.cursor.y += self.style.item_spacing.y;
        self.line_bottom = self.cursor.y;
    }
    pub fn separator(&mut self) {
        let w = self.available_width();
        let rect = self.allocate(Vec2::new(w, 1.0));
        let color = self.style.separator;
        self.draw.line(
            Vec2::new(rect.min.x, rect.min.y),
            Vec2::new(rect.max.x, rect.min.y),
            color,
            1.0,
        );
    }

    fn hovered(&self, rect: Rect) -> bool {
        rect.contains(self.input.mouse_pos) && self.draw.current_clip().contains(self.input.mouse_pos)
    }

    /// Shared button behaviour: press inside arms the widget, releasing
    /// inside clicks. Returns (hovered, held, clicked).
    fn button_behavior(&mut self, id: Id, rect: Rect) -> (bool, bool, bool) {
        let hovered = self.hovered(rect);
        if hovered {
            self.hot = Some(id);
        }
        if hovered && self.input.mouse_clicked(MouseButton::Left) && self.active.is_none() {
            self.active = Some(id);
        }
        let held = self.active == Some(id) && self.input.mouse_down(MouseButton::Left);
        let mut clicked = false;
        if self.active == Some(id) && self.input.mouse_released(MouseButton::Left) {
            clicked = hovered;
            self.active = None;
        }
        (hovered, held, clicked)
    }

    // ---- windows ------------------------------------------------------

    pub fn set_next_window_pos(&mut self, pos: Vec2) {
        self.next_window_pos = Some(pos);
    }
    pub fn set_next_window_size(&mut self, size: Vec2) {
        self.next_window_size = Some(size);
    }
    pub fn set_window_collapsed(&mut self, title: &str, collapsed: bool) {
        let id = IdStack::new().make_id(title);
        if let Some(state) = self.windows.get_mut(&id) {
            state.collapsed = collapsed;
        }
    }
    pub fn is_window_collapsed(&self, title: &str) -> bool {
        let id = IdStack::new().make_id(title);
        self.windows.get(&id).map(|s| s.collapsed).unwrap_or(false)
    }

    /// Begin a window. Returns false when collapsed (content hidden);
    /// `end_window` must be called either way.
    pub fn begin_window(&mut self, title: &str, default_pos: Vec2, default_size: Vec2) -> bool {
        let id = self.ids.make_id(title);
        let style = self.style.clone();
        let state = self.windows.entry(id).or_insert(WindowState {
            pos: default_pos,
            size: default_size.max(style.min_window_size),
            collapsed: false,
        });
        if let Some(pos) = self.next_window_pos.take() {
            state.pos = pos;
        }
        if let Some(size) = self.next_window_size.take() {
            state.size = size.max(style.min_window_size);
        }
        let mut state = *state;

        let title_rect = Rect::from_pos_size(state.pos, Vec2::new(state.size.x, style.title_bar_height));
        let collapse_rect = Rect::from_pos_size(
            state.pos + Vec2::new(4.0, (style.title_bar_height - 14.0) * 0.5),
            Vec2::new(14.0, 14.0),
        );
        let move_id = Id(hash_bytes(id.0, b"move"));
        let resize_id = Id(hash_bytes(id.0, b"resize"));
        let collapse_id = Id(hash_bytes(id.0, b"collapse"));

        let (_, _, collapse_clicked) = self.button_behavior(collapse_id, collapse_rect);
        if collapse_clicked {
            state.collapsed = !state.collapsed;
        }
        // Title drag (not on the collapse box).
        if self.hovered(title_rect)
            && !collapse_rect.contains(self.input.mouse_pos)
            && self.input.mouse_clicked(MouseButton::Left)
            && self.active.is_none()
        {
            self.active = Some(move_id);
        }
        if self.active == Some(move_id) && self.input.mouse_down(MouseButton::Left) {
            state.pos = state.pos + self.input.mouse_delta;
        }
        // Resize handle, bottom-right corner.
        if !state.collapsed {
            let handle = Rect::from_pos_size(
                state.pos + state.size - Vec2::new(14.0, 14.0),
                Vec2::new(14.0, 14.0),
            );
            if self.hovered(handle)
                && self.input.mouse_clicked(MouseButton::Left)
                && self.active.is_none()
            {
                self.active = Some(resize_id);
            }
            if self.active == Some(resize_id) && self.input.mouse_down(MouseButton::Left) {
                state.size = (state.size + self.input.mouse_delta).max(style.min_window_size);
            }
        }
        if let Some(stored) = self.windows.get_mut(&id) {
            *stored = state;
        }

        let visible_height = if state.collapsed { style.title_bar_height } else { state.size.y };
        let rect = Rect::from_pos_size(state.pos, Vec2::new(state.size.x, visible_height));
        self.window_rects.push(rect);

        let title_active = self.active == Some(move_id) || self.hovered(title_rect);
        self.draw.filled_rect(rect, style.window_bg, style.rounding);
        self.draw.filled_rect(
            Rect::from_pos_size(state.pos, Vec2::new(state.size.x, style.title_bar_height)),
            if title_active { style.title_bg_active } else { style.title_bg },
            style.rounding,
        );
        self.draw.rect_outline(rect, style.border, 1.0, style.rounding);
        // Collapse arrow: right when collapsed, down when open.
        let c = collapse_rect.center();
        let (a, b, d) = if state.collapsed {
            (
                Vec2::new(c.x - 3.0, c.y - 5.0),
                Vec2::new(c.x - 3.0, c.y + 5.0),
                Vec2::new(c.x + 4.0, c.y),
            )
        } else {
            (
                Vec2::new(c.x - 5.0, c.y - 3.0),
                Vec2::new(c.x + 5.0, c.y - 3.0),
                Vec2::new(c.x, c.y + 4.0),
            )
        };
        self.draw.triangle(a, b, d, style.text);
        let (display, _) = parse_label(title);
        self.draw.text(
            state.pos + Vec2::new(24.0, (style.title_bar_height - style.font_size) * 0.5),
            display,
            style.text,
            style.font_size,
        );
        if !state.collapsed {
            // Resize grip lines.
            let corner = state.pos + state.size;
            for i in 0..3 {
                let off = 4.0 + i as f32 * 4.0;
                self.draw.line(
                    Vec2::new(corner.x - off, corner.y - 2.0),
                    Vec2::new(corner.x - 2.0, corner.y - off),
                    style.border,
                    1.0,
                );
            }
        }

        let frame = WindowFrame {
            rect,
            saved_cursor: self.cursor,
            saved_indent: self.indent,
            saved_left: self.content_left,
            saved_right: self.content_right,
        };
        self.window_stack.push(frame);
        self.ids.push(title);
        let content_rect = Rect::new(
            state.pos + Vec2::new(0.0, style.title_bar_height),
            state.pos + Vec2::new(state.size.x, visible_height),
        );
        self.draw.push_clip(content_rect);
        self.content_left = state.pos.x + style.window_padding.x;
        self.content_right = state.pos.x + state.size.x - style.window_padding.x;
        self.indent = 0.0;
        self.cursor = Vec2::new(
            self.content_left,
            state.pos.y + style.title_bar_height + style.window_padding.y,
        );
        self.line_bottom = self.cursor.y;
        self.same_line = false;
        !state.collapsed
    }

    pub fn end_window(&mut self) {
        if let Some(frame) = self.window_stack.pop() {
            self.draw.pop_clip();
            self.ids.pop();
            self.cursor = frame.saved_cursor;
            self.indent = frame.saved_indent;
            self.content_left = frame.saved_left;
            self.content_right = frame.saved_right;
            // last_item intentionally not restored: hosts query the
            // rect of the widget they just built, even after end_window.
            self.same_line = false;
            let _ = frame.rect;
        }
    }

    // ---- widgets ------------------------------------------------------

    pub fn text(&mut self, text: &str) {
        self.text_colored(text, self.style.text);
    }
    pub fn text_disabled(&mut self, text: &str) {
        self.text_colored(text, self.style.text_disabled);
    }
    pub fn text_colored(&mut self, text: &str, color: Color) {
        let (display, _) = parse_label(text);
        let size = measure_text(display, self.style.font_size);
        let rect = self.allocate(size);
        self.draw.text(rect.min, display, color, self.style.font_size);
    }
    pub fn bullet_text(&mut self, text: &str) {
        let (display, _) = parse_label(text);
        let size = measure_text(display, self.style.font_size) + Vec2::new(14.0, 0.0);
        let rect = self.allocate(size);
        self.draw.circle_filled(
            Vec2::new(rect.min.x + 4.0, rect.center().y),
            3.0,
            self.style.text,
        );
        self.draw.text(
            rect.min + Vec2::new(14.0, 0.0),
            display,
            self.style.text,
            self.style.font_size,
        );
    }

    pub fn button(&mut self, label: &str) -> bool {
        let id = self.ids.make_id(label);
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        let text_size = measure_text(display, style.font_size);
        let size = text_size + style.frame_padding * 2.0;
        let rect = self.allocate(size);
        let (hovered, held, clicked) = self.button_behavior(id, rect);
        let bg = if held {
            style.button_active
        } else if hovered {
            style.button_hovered
        } else {
            style.button
        };
        self.draw.filled_rect(rect, bg, style.rounding);
        self.draw.text(rect.min + style.frame_padding, display, style.text, style.font_size);
        clicked
    }

    pub fn checkbox(&mut self, label: &str, value: &mut bool) -> bool {
        let id = self.ids.make_id(label);
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        let box_size = style.row_height();
        let text_size = measure_text(display, style.font_size);
        let size = Vec2::new(box_size + style.item_spacing.x + text_size.x, box_size);
        let rect = self.allocate(size);
        let (_, _, clicked) = self.button_behavior(id, rect);
        let mut changed = false;
        if clicked {
            *value = !*value;
            changed = true;
        }
        let box_rect = Rect::from_pos_size(rect.min, Vec2::new(box_size, box_size));
        let hovered = self.hovered(rect);
        self.draw.filled_rect(
            box_rect,
            if hovered { style.frame_bg_hovered } else { style.frame_bg },
            style.rounding,
        );
        if *value {
            let m = box_rect.min;
            let s = box_size;
            self.draw.polyline(
                vec![
                    Vec2::new(m.x + s * 0.22, m.y + s * 0.52),
                    Vec2::new(m.x + s * 0.42, m.y + s * 0.74),
                    Vec2::new(m.x + s * 0.80, m.y + s * 0.26),
                ],
                style.check_mark,
                2.0,
                false,
            );
        }
        self.draw.text(
            Vec2::new(rect.min.x + box_size + style.item_spacing.x, rect.min.y + style.frame_padding.y),
            display,
            style.text,
            style.font_size,
        );
        changed
    }

    pub fn selectable(&mut self, label: &str, selected: bool) -> bool {
        let id = self.ids.make_id(label);
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        let size = Vec2::new(self.available_width().max(40.0), style.row_height());
        let rect = self.allocate(size);
        let (hovered, _, clicked) = self.button_behavior(id, rect);
        if selected {
            self.draw.filled_rect(rect, style.selected, style.rounding);
        } else if hovered {
            self.draw.filled_rect(rect, style.header_hovered, style.rounding);
        }
        self.draw.text(
            rect.min + Vec2::new(style.frame_padding.x, style.frame_padding.y),
            display,
            style.text,
            style.font_size,
        );
        clicked
    }

    /// Horizontal slider. Click or drag on the track; returns true when
    /// the value changed this frame. `min > max` is treated as swapped
    /// by clamping against both ends.
    pub fn slider_f32(&mut self, label: &str, value: &mut f32, min: f32, max: f32) -> bool {
        let id = self.ids.make_id(label);
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        let label_w = measure_text(display, style.font_size).x;
        let total_w = style.slider_width + style.item_spacing.x + label_w;
        let rect = self.allocate(Vec2::new(total_w, style.row_height()));
        let track = Rect::from_pos_size(rect.min, Vec2::new(style.slider_width, style.row_height()));

        if self.hovered(track) {
            self.hot = Some(id);
            if self.input.mouse_clicked(MouseButton::Left) && self.active.is_none() {
                self.active = Some(id);
            }
        }
        let mut changed = false;
        if self.active == Some(id) && self.input.mouse_down(MouseButton::Left) {
            let frac = ((self.input.mouse_pos.x - track.min.x) / track.width()).clamp(0.0, 1.0);
            let new_value = lo + frac * (hi - lo);
            if (new_value - *value).abs() > f32::EPSILON {
                *value = new_value;
                changed = true;
            }
        }
        if self.active == Some(id) && self.input.mouse_released(MouseButton::Left) {
            self.active = None;
        }
        *value = value.clamp(lo, hi);
        let frac = if hi > lo { (*value - lo) / (hi - lo) } else { 0.0 };

        let hovered = self.hovered(track);
        self.draw.filled_rect(
            track,
            if hovered { style.frame_bg_hovered } else { style.frame_bg },
            style.rounding,
        );
        let fill = Rect::from_pos_size(track.min, Vec2::new(track.width() * frac, track.height()));
        self.draw.filled_rect(fill, style.selected, style.rounding);
        let grab_x = track.min.x + frac * track.width();
        let grab = Rect::from_pos_size(
            Vec2::new(grab_x - 5.0, track.min.y + 2.0),
            Vec2::new(10.0, track.height() - 4.0),
        );
        self.draw.filled_rect(grab, style.slider_grab, style.rounding);
        let value_text = format!("{:.2}", value);
        let vt_size = measure_text(&value_text, style.font_size);
        self.draw.text(
            Vec2::new(track.center().x - vt_size.x * 0.5, track.min.y + style.frame_padding.y),
            value_text,
            style.text,
            style.font_size,
        );
        self.draw.text(
            Vec2::new(track.max.x + style.item_spacing.x, rect.min.y + style.frame_padding.y),
            display,
            style.text,
            style.font_size,
        );
        changed
    }

    pub fn slider_i32(&mut self, label: &str, value: &mut i32, min: i32, max: i32) -> bool {
        let mut f = *value as f32;
        let _ = self.slider_f32(label, &mut f, min as f32, max as f32);
        let rounded = (f.round() as i32).clamp(min.min(max), min.max(max));
        if rounded != *value {
            *value = rounded;
            true
        } else {
            false
        }
    }

    pub fn progress_bar(&mut self, fraction: f32, overlay: Option<&str>) {
        let style = self.style.clone();
        let size = Vec2::new(self.available_width().max(40.0), style.row_height());
        let rect = self.allocate(size);
        self.draw.filled_rect(rect, style.frame_bg, style.rounding);
        let fill = Rect::from_pos_size(
            rect.min,
            Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
        );
        self.draw.filled_rect(fill, style.selected, style.rounding);
        if let Some(text) = overlay {
            let ts = measure_text(text, style.font_size);
            self.draw.text(
                Vec2::new(rect.center().x - ts.x * 0.5, rect.min.y + style.frame_padding.y),
                text,
                style.text,
                style.font_size,
            );
        }
    }

    /// Tree node: click toggles. When it returns true, draw children and
    /// call `tree_pop()`; when false, draw nothing (no pop).
    pub fn tree_node(&mut self, label: &str) -> bool {
        self.tree_node_with_default(label, false, false)
    }
    pub fn tree_node_open(&mut self, label: &str, default_open: bool) -> bool {
        self.tree_node_with_default(label, default_open, false)
    }
    /// Like `tree_node` but with a full-width header background.
    pub fn collapsing_header(&mut self, label: &str) -> bool {
        self.tree_node_with_default(label, false, true)
    }

    fn tree_node_with_default(&mut self, label: &str, default_open: bool, header: bool) -> bool {
        let id = self.ids.make_id(label);
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        let size = Vec2::new(self.available_width().max(40.0), style.row_height());
        let rect = self.allocate(size);
        let (hovered, _, clicked) = self.button_behavior(id, rect);
        let open = {
            let entry = self.tree_open.entry(id).or_insert(default_open);
            if clicked {
                *entry = !*entry;
            }
            *entry
        };
        if header {
            self.draw.filled_rect(
                rect,
                if hovered { style.header_hovered } else { style.header },
                style.rounding,
            );
        } else if hovered {
            self.draw.filled_rect(rect, style.header_hovered, style.rounding);
        }
        let arrow_center = Vec2::new(rect.min.x + 9.0, rect.center().y);
        let (a, b, c) = if open {
            (
                Vec2::new(arrow_center.x - 5.0, arrow_center.y - 3.0),
                Vec2::new(arrow_center.x + 5.0, arrow_center.y - 3.0),
                Vec2::new(arrow_center.x, arrow_center.y + 4.0),
            )
        } else {
            (
                Vec2::new(arrow_center.x - 3.0, arrow_center.y - 5.0),
                Vec2::new(arrow_center.x - 3.0, arrow_center.y + 5.0),
                Vec2::new(arrow_center.x + 4.0, arrow_center.y),
            )
        };
        self.draw.triangle(a, b, c, style.text);
        self.draw.text(
            Vec2::new(rect.min.x + 20.0, rect.min.y + style.frame_padding.y),
            display,
            style.text,
            style.font_size,
        );
        if open {
            self.indent();
        }
        open
    }

    pub fn tree_pop(&mut self) {
        self.unindent();
    }
    pub fn set_tree_open(&mut self, label: &str, open: bool) {
        let id = self.ids.make_id(label);
        self.tree_open.insert(id, open);
    }

    /// Line plot (FPS/memory graph). `range: None` auto-scales.
    pub fn plot_lines(&mut self, label: &str, values: &[f32], range: Option<(f32, f32)>, height: f32) {
        let (display, _) = parse_label(label);
        let style = self.style.clone();
        if !display.is_empty() {
            self.text(display);
        }
        let size = Vec2::new(self.available_width().max(40.0), height.max(10.0));
        let rect = self.allocate(size);
        self.draw.filled_rect(rect, style.plot_bg, style.rounding);
        self.draw.rect_outline(rect, style.border, 1.0, style.rounding);
        let inner = Rect::new(rect.min + Vec2::new(2.0, 2.0), rect.max - Vec2::new(2.0, 2.0));
        let points = plot_points(values, inner, range);
        if points.len() >= 2 {
            self.draw.polyline(points, style.plot_line, 1.5, false);
        } else if points.len() == 1 {
            self.draw.circle_filled(points[0], 2.0, style.plot_line);
        } else {
            self.draw.text(
                rect.min + Vec2::new(6.0, 4.0),
                "no data",
                style.text_disabled,
                style.font_size,
            );
        }
        // Min/max readouts in the corners.
        let finite: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
        if let (Some(lo), Some(hi)) = (
            finite.iter().copied().fold(None, |a: Option<f32>, v| Some(a.map_or(v, |x| x.min(v)))),
            finite.iter().copied().fold(None, |a: Option<f32>, v| Some(a.map_or(v, |x| x.max(v)))),
        ) {
            let small = style.font_size * 0.8;
            self.draw.text(rect.min + Vec2::new(4.0, 2.0), format!("{hi:.1}"), style.text_disabled, small);
            self.draw.text(
                Vec2::new(rect.min.x + 4.0, rect.max.y - small - 2.0),
                format!("{lo:.1}"),
                style.text_disabled,
                small,
            );
        }
    }

    pub fn plot_history(&mut self, label: &str, history: &SeriesHistory, range: Option<(f32, f32)>, height: f32) {
        let values = history.values();
        self.plot_lines(label, &values, range, height);
    }
}
