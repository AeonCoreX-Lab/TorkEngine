//! Visual style for the debug overlay: colours and metrics in one place
//! so the host can theme it without touching widget code.

use crate::geometry::{Color, Vec2};

#[derive(Clone, Debug)]
pub struct Style {
    pub font_size: f32,
    pub window_padding: Vec2,
    pub item_spacing: Vec2,
    pub frame_padding: Vec2,
    pub title_bar_height: f32,
    pub indent_width: f32,
    pub rounding: f32,
    pub slider_width: f32,
    pub min_window_size: Vec2,

    pub window_bg: Color,
    pub title_bg: Color,
    pub title_bg_active: Color,
    pub border: Color,
    pub text: Color,
    pub text_disabled: Color,
    pub button: Color,
    pub button_hovered: Color,
    pub button_active: Color,
    pub frame_bg: Color,
    pub frame_bg_hovered: Color,
    pub check_mark: Color,
    pub slider_grab: Color,
    pub header: Color,
    pub header_hovered: Color,
    pub selected: Color,
    pub plot_line: Color,
    pub plot_bg: Color,
    pub separator: Color,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            font_size: 14.0,
            window_padding: Vec2::new(8.0, 8.0),
            item_spacing: Vec2::new(6.0, 4.0),
            frame_padding: Vec2::new(6.0, 3.0),
            title_bar_height: 22.0,
            indent_width: 18.0,
            rounding: 4.0,
            slider_width: 160.0,
            min_window_size: Vec2::new(120.0, 60.0),

            window_bg: Color::rgba(24, 26, 32, 235),
            title_bg: Color::rgba(38, 42, 54, 255),
            title_bg_active: Color::rgba(52, 60, 84, 255),
            border: Color::rgba(90, 98, 120, 255),
            text: Color::rgb(230, 233, 240),
            text_disabled: Color::rgb(140, 146, 160),
            button: Color::rgba(56, 64, 84, 255),
            button_hovered: Color::rgba(72, 82, 108, 255),
            button_active: Color::rgba(96, 110, 148, 255),
            frame_bg: Color::rgba(40, 44, 56, 255),
            frame_bg_hovered: Color::rgba(52, 58, 74, 255),
            check_mark: Color::rgb(110, 200, 140),
            slider_grab: Color::rgb(120, 170, 255),
            header: Color::rgba(44, 50, 66, 255),
            header_hovered: Color::rgba(58, 66, 88, 255),
            selected: Color::rgba(64, 92, 150, 255),
            plot_line: Color::rgb(120, 200, 255),
            plot_bg: Color::rgba(16, 18, 24, 255),
            separator: Color::rgba(90, 98, 120, 180),
        }
    }
}

impl Style {
    /// Height of one standard widget row (text line + frame padding).
    pub fn row_height(&self) -> f32 {
        self.font_size + self.frame_padding.y * 2.0
    }
}
