//! Ready-made performance overlay window: FPS + frame-time + memory
//! graphs and counters, built from the core widgets.

use crate::geometry::Vec2;
use crate::plot::{FpsMeter, SeriesHistory};
use crate::ui::Ui;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerfStats {
    pub memory_mb: f32,
    pub draw_calls: usize,
    pub triangles: usize,
    pub entity_count: usize,
}

/// Stateful perf overlay: owns the histories, host feeds it per frame.
#[derive(Clone, Debug)]
pub struct PerfOverlay {
    pub fps: FpsMeter,
    pub memory_history: SeriesHistory,
    pub visible: bool,
}

impl Default for PerfOverlay {
    fn default() -> Self {
        PerfOverlay::new(240)
    }
}

impl PerfOverlay {
    pub fn new(history_capacity: usize) -> Self {
        PerfOverlay {
            fps: FpsMeter::new(history_capacity),
            memory_history: SeriesHistory::new(history_capacity),
            visible: true,
        }
    }

    pub fn push_frame(&mut self, delta_time_secs: f32, memory_mb: f32) {
        self.fps.push_frame(delta_time_secs);
        if memory_mb.is_finite() && memory_mb >= 0.0 {
            self.memory_history.push(memory_mb);
        }
    }

    /// Draw the overlay window (no-op when hidden). Returns true when
    /// the window content was drawn.
    pub fn draw(&mut self, ui: &mut Ui, stats: &PerfStats) -> bool {
        if !self.visible {
            return false;
        }
        let mut drawn = false;
        if ui.begin_window("Performance", Vec2::new(16.0, 16.0), Vec2::new(340.0, 330.0)) {
            drawn = true;
            ui.text(&format!("FPS: {:.1}   frame: {:.2} ms", self.fps.fps(), self.fps.frame_ms()));
            ui.plot_history("FPS", &self.fps.fps_history, Some((0.0, 120.0)), 60.0);
            ui.plot_history("Frame ms", &self.fps.frame_ms_history, Some((0.0, 33.3)), 60.0);
            ui.text(&format!("Memory: {:.1} MB", stats.memory_mb));
            ui.plot_history("Memory MB", &self.memory_history, None, 50.0);
            ui.separator();
            ui.text(&format!("Draw calls: {}", stats.draw_calls));
            ui.text(&format!("Triangles: {}", stats.triangles));
            ui.text(&format!("Entities: {}", stats.entity_count));
        }
        ui.end_window();
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_draws_window_with_graphs() {
        let mut overlay = PerfOverlay::new(120);
        for _ in 0..30 {
            overlay.push_frame(1.0 / 60.0, 256.0);
        }
        let mut ui = Ui::new();
        ui.begin_frame();
        let stats = PerfStats { memory_mb: 256.0, draw_calls: 42, triangles: 10_000, entity_count: 7 };
        assert!(overlay.draw(&mut ui, &stats));
        let dl = ui.end_frame();
        assert!(dl.count_kind("polyline") >= 3, "fps/frame/memory graphs");
        assert!(dl.texts().iter().any(|t| t.starts_with("FPS:")));
        assert!(dl.texts().iter().any(|t| *t == "Draw calls: 42"));

        overlay.visible = false;
        ui.begin_frame();
        assert!(!overlay.draw(&mut ui, &stats));
        assert!(ui.end_frame().is_empty());
    }
}
