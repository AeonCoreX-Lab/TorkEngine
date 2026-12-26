//! Time-series history and plot geometry (FPS / frame-time / memory
//! graphs). The widget that draws a plot lives in `ui`; this module is
//! the data + normalisation math so it can be tested without a frame.

use crate::geometry::{Rect, Vec2};

/// Fixed-capacity ring of samples, oldest overwritten first.
#[derive(Clone, Debug)]
pub struct SeriesHistory {
    buf: Vec<f32>,
    head: usize, // next write index
    len: usize,
}

impl SeriesHistory {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        SeriesHistory { buf: vec![0.0; capacity], head: 0, len: 0 }
    }
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn push(&mut self, value: f32) {
        self.buf[self.head] = value;
        self.head = (self.head + 1) % self.buf.len();
        if self.len < self.buf.len() {
            self.len += 1;
        }
    }
    /// Samples oldest → newest.
    pub fn values(&self) -> Vec<f32> {
        let cap = self.buf.len();
        let start = (self.head + cap - self.len) % cap;
        (0..self.len).map(|i| self.buf[(start + i) % cap]).collect()
    }
    pub fn last(&self) -> Option<f32> {
        if self.len == 0 {
            None
        } else {
            Some(self.buf[(self.head + self.buf.len() - 1) % self.buf.len()])
        }
    }
    fn finite(&self) -> impl Iterator<Item = f32> + '_ {
        self.values().into_iter().filter(|v| v.is_finite())
    }
    pub fn min(&self) -> Option<f32> {
        self.finite().fold(None, |acc: Option<f32>, v| Some(acc.map_or(v, |a| a.min(v))))
    }
    pub fn max(&self) -> Option<f32> {
        self.finite().fold(None, |acc: Option<f32>, v| Some(acc.map_or(v, |a| a.max(v))))
    }
    pub fn mean(&self) -> Option<f32> {
        let (sum, count) = self.finite().fold((0.0f32, 0usize), |(s, c), v| (s + v, c + 1));
        if count == 0 {
            None
        } else {
            Some(sum / count as f32)
        }
    }
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

/// Frame-time tracker feeding an FPS graph and a frame-ms graph.
#[derive(Clone, Debug)]
pub struct FpsMeter {
    pub fps_history: SeriesHistory,
    pub frame_ms_history: SeriesHistory,
    smoothed_fps: f32,
}

impl FpsMeter {
    pub fn new(history_capacity: usize) -> Self {
        FpsMeter {
            fps_history: SeriesHistory::new(history_capacity),
            frame_ms_history: SeriesHistory::new(history_capacity),
            smoothed_fps: 0.0,
        }
    }
    /// Record one frame. Non-positive / non-finite dt is ignored.
    pub fn push_frame(&mut self, delta_time_secs: f32) {
        if !delta_time_secs.is_finite() || delta_time_secs <= 0.0 {
            return;
        }
        let fps = 1.0 / delta_time_secs;
        self.fps_history.push(fps);
        self.frame_ms_history.push(delta_time_secs * 1000.0);
        // Exponential smoothing so the readout does not jitter per frame.
        self.smoothed_fps = if self.smoothed_fps == 0.0 {
            fps
        } else {
            self.smoothed_fps + (fps - self.smoothed_fps) * 0.05
        };
    }
    pub fn fps(&self) -> f32 {
        self.smoothed_fps
    }
    pub fn frame_ms(&self) -> f32 {
        self.frame_ms_history.last().unwrap_or(0.0)
    }
}

/// Map samples to polyline points inside `rect`. `range` fixes the value
/// scale; `None` auto-scales to the finite min/max (padded when flat).
/// Non-finite samples are skipped (the line bridges over them); values
/// outside the range are clamped to the rect.
pub fn plot_points(values: &[f32], rect: Rect, range: Option<(f32, f32)>) -> Vec<Vec2> {
    let finite: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Vec::new();
    }
    let (mut lo, mut hi) = match range {
        Some((lo, hi)) if hi > lo => (lo, hi),
        _ => {
            let lo = finite.iter().copied().fold(f32::MAX, f32::min);
            let hi = finite.iter().copied().fold(f32::MIN, f32::max);
            (lo, hi)
        }
    };
    if hi - lo < f32::EPSILON {
        lo -= 0.5;
        hi += 0.5;
    }
    let n = values.len();
    let mut points = Vec::with_capacity(finite.len());
    for (i, v) in values.iter().enumerate() {
        if !v.is_finite() {
            continue;
        }
        let tx = if n <= 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
        let ty = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        points.push(Vec2::new(
            rect.min.x + tx * rect.width(),
            rect.max.y - ty * rect.height(),
        ));
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_wraps_oldest_first() {
        let mut h = SeriesHistory::new(3);
        for v in [1.0, 2.0, 3.0, 4.0, 5.0] {
            h.push(v);
        }
        assert_eq!(h.values(), vec![3.0, 4.0, 5.0]);
        assert_eq!(h.last(), Some(5.0));
        assert_eq!(h.min(), Some(3.0));
        assert_eq!(h.max(), Some(5.0));
        assert_eq!(h.mean(), Some(4.0));
    }

    #[test]
    fn fps_meter_tracks_and_ignores_bad_dt() {
        let mut m = FpsMeter::new(120);
        m.push_frame(0.0);
        m.push_frame(f32::NAN);
        assert_eq!(m.fps(), 0.0);
        for _ in 0..60 {
            m.push_frame(1.0 / 60.0);
        }
        assert!((m.fps() - 60.0).abs() < 0.5);
        assert!((m.frame_ms() - 16.667).abs() < 0.01);
        assert_eq!(m.fps_history.len(), 60);
    }

    #[test]
    fn plot_points_scale_clamp_and_skip_nan() {
        let rect = Rect::from_pos_size(Vec2::new(0.0, 0.0), Vec2::new(100.0, 50.0));
        let pts = plot_points(&[0.0, 50.0, 100.0], rect, Some((0.0, 100.0)));
        assert_eq!(pts.len(), 3);
        assert_eq!(pts[0], Vec2::new(0.0, 50.0)); // min at bottom
        assert_eq!(pts[2], Vec2::new(100.0, 0.0)); // max at top
        let clamped = plot_points(&[-10.0, 200.0], rect, Some((0.0, 100.0)));
        assert_eq!(clamped[0].y, 50.0);
        assert_eq!(clamped[1].y, 0.0);
        let with_nan = plot_points(&[1.0, f32::NAN, 3.0], rect, None);
        assert_eq!(with_nan.len(), 2);
        assert!(plot_points(&[], rect, None).is_empty());
        // Flat series still produces points (padded range).
        assert_eq!(plot_points(&[7.0, 7.0], rect, None).len(), 2);
    }
}
