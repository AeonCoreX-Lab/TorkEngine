//! Low-latency input queue and anti-lag frame pacing.
//!
//! Two client-side latency techniques, as decision logic:
//!
//! - **Sub-frame input polling**: input devices are polled faster
//!   than the render rate (e.g. 1000 Hz mouse into a 144 Hz frame),
//!   each sample stamped with a microsecond time. At simulation /
//!   render time the queue hands over the freshest sample at or
//!   before that moment, so aim reflects the last sub-millisecond
//!   movement instead of the last frame boundary. The queue is
//!   depth-limited: stale samples are dropped, never queued up.
//! - **Render-queue depth limiter / anti-lag pacing**: frames queued
//!   ahead of the display add a full frame of latency each. The
//!   pacer keeps at most `max_queued_frames` (typically 1) in
//!   flight, tells the renderer to wait rather than run ahead, and
//!   drops stale work after a hitch instead of playing catch-up.
//!
//! Honest limits: this module decides *when* and *which sample*; it
//! does not poll devices, present frames, or talk to a GPU/driver.
//! Actual latency also depends on the OS compositor, display, and
//! driver queue settings, which are outside any engine crate.

use std::collections::VecDeque;

/// One timestamped input sample from a sub-frame poll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputSample {
    /// Monotonic microsecond timestamp of the poll.
    pub time_us: u64,
    /// Game-defined button bitfield.
    pub buttons: u32,
    /// Analog axes, -1.0..=1.0 by convention.
    pub axis_x: f32,
    pub axis_y: f32,
    /// Accumulated look delta since the previous sample, degrees.
    pub yaw_delta_deg: f32,
    pub pitch_delta_deg: f32,
}

/// Depth-limited queue of timestamped input samples, oldest first.
#[derive(Clone, Debug)]
pub struct InputQueue {
    samples: VecDeque<InputSample>,
    max_depth: usize,
    dropped_stale: u64,
}

impl InputQueue {
    /// `max_depth` caps buffered samples; pushing beyond it drops the
    /// oldest. At 1000 Hz polling and 128 Hz simulation, depth 16
    /// covers ~2 ticks of samples.
    pub fn new(max_depth: usize) -> Self {
        InputQueue {
            samples: VecDeque::new(),
            max_depth: max_depth.max(1),
            dropped_stale: 0,
        }
    }

    pub fn depth(&self) -> usize {
        self.samples.len()
    }

    /// Samples dropped because the queue was full (a sign the
    /// consumer is behind the poll rate).
    pub fn dropped_stale(&self) -> u64 {
        self.dropped_stale
    }

    /// Push a sample. Out-of-order samples (timestamp older than the
    /// newest queued) are rejected — a late sample is stale by
    /// definition in a latency queue. Returns whether it was queued.
    pub fn push(&mut self, sample: InputSample) -> bool {
        if let Some(newest) = self.samples.back() {
            if sample.time_us < newest.time_us {
                return false;
            }
        }
        self.samples.push_back(sample);
        while self.samples.len() > self.max_depth {
            self.samples.pop_front();
            self.dropped_stale += 1;
        }
        true
    }

    /// The freshest sample at or before `now_us`, without consuming.
    pub fn peek_latest(&self, now_us: u64) -> Option<&InputSample> {
        self.samples.iter().rev().find(|s| s.time_us <= now_us)
    }

    /// Consume and return the freshest sample at or before `now_us`,
    /// discarding everything older (superseded). Samples stamped in
    /// the future stay queued. Look deltas of discarded samples are
    /// *summed into* the returned sample so no mouse movement is
    /// lost between polls — only button/axis state is latest-wins.
    pub fn take_latest(&mut self, now_us: u64) -> Option<InputSample> {
        let mut latest: Option<InputSample> = None;
        let mut yaw_sum = 0.0f32;
        let mut pitch_sum = 0.0f32;
        while let Some(front) = self.samples.front() {
            if front.time_us > now_us {
                break;
            }
            let sample = self.samples.pop_front().unwrap();
            yaw_sum += sample.yaw_delta_deg;
            pitch_sum += sample.pitch_delta_deg;
            latest = Some(sample);
        }
        latest.map(|mut sample| {
            sample.yaw_delta_deg = yaw_sum;
            sample.pitch_delta_deg = pitch_sum;
            sample
        })
    }

    /// Age of the freshest queued sample relative to `now_us`
    /// (input staleness), or `None` if the queue is empty.
    pub fn latest_age_us(&self, now_us: u64) -> Option<u64> {
        self.samples
            .back()
            .map(|s| now_us.saturating_sub(s.time_us))
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

/// What the renderer should do this iteration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaceDecision {
    /// Start rendering a new frame now.
    RenderNow,
    /// Wait this many microseconds before rendering (running ahead
    /// of the display would only queue latency).
    Wait { us: u64 },
    /// Too many frames are already queued; drop this many stale
    /// queued frames instead of rendering more.
    DropStale { frames: usize },
}

/// Anti-lag frame pacer: bounds the render queue and paces frame
/// starts to the display interval.
#[derive(Clone, Copy, Debug)]
pub struct FramePacer {
    /// Display frame interval, e.g. 6_944 us for 144 Hz.
    pub target_frame_us: u64,
    /// Maximum frames allowed in flight (rendering + queued).
    /// 1 is the low-latency choice; 2 trades latency for smoothness.
    pub max_queued_frames: usize,
    /// Safety margin: start rendering this early before the deadline
    /// so the frame is ready for the next refresh.
    pub margin_us: u64,
}

impl FramePacer {
    pub fn for_refresh_hz(hz: u32) -> Self {
        FramePacer {
            target_frame_us: 1_000_000 / hz.max(1) as u64,
            max_queued_frames: 1,
            margin_us: 500,
        }
    }

    /// Decide whether to render now.
    ///
    /// `now_us`: monotonic now. `last_present_us`: when the previous
    /// frame was presented (or frame start, consistently).
    /// `queued_frames`: frames rendered/queued but not yet presented.
    pub fn plan(&self, now_us: u64, last_present_us: u64, queued_frames: usize) -> PaceDecision {
        if queued_frames > self.max_queued_frames {
            return PaceDecision::DropStale {
                frames: queued_frames - self.max_queued_frames,
            };
        }
        if queued_frames == self.max_queued_frames && self.max_queued_frames > 0 {
            // A frame is already in flight for the next refresh;
            // rendering another now would queue a frame of latency.
            let next_deadline = last_present_us + self.target_frame_us;
            let wake = next_deadline.saturating_sub(self.margin_us);
            if now_us < wake {
                return PaceDecision::Wait { us: wake - now_us };
            }
        }
        PaceDecision::RenderNow
    }

    /// End-to-end input latency estimate: sample time to present time.
    pub fn input_latency_us(sample_time_us: u64, present_time_us: u64) -> u64 {
        present_time_us.saturating_sub(sample_time_us)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(time_us: u64, yaw_delta_deg: f32) -> InputSample {
        InputSample {
            time_us,
            buttons: 0,
            axis_x: 0.0,
            axis_y: 0.0,
            yaw_delta_deg,
            pitch_delta_deg: 0.0,
        }
    }

    #[test]
    fn sub_frame_polling_freshest_sample_wins() {
        // 1000 Hz polling into a frame at t=7_812 us (128 Hz tick).
        let mut queue = InputQueue::new(16);
        for i in 0..8u64 {
            assert!(queue.push(sample(i * 1_000, 0.1)));
        }
        let taken = queue.take_latest(7_812).unwrap();
        // Freshest sample is t=7_000, not the frame-boundary t=0.
        assert_eq!(taken.time_us, 7_000);
        // Look deltas from all 8 polls are summed, none lost.
        assert!((taken.yaw_delta_deg - 0.8).abs() < 1e-6);
        assert_eq!(queue.depth(), 0);
        // Nothing left at that time.
        assert!(queue.take_latest(7_812).is_none());
    }

    #[test]
    fn future_samples_stay_queued_and_out_of_order_rejected() {
        let mut queue = InputQueue::new(4);
        assert!(queue.push(sample(5_000, 1.0)));
        assert!(queue.push(sample(9_000, 2.0)));
        assert!(!queue.push(sample(7_000, 3.0))); // out of order
        let taken = queue.take_latest(6_000).unwrap();
        assert_eq!(taken.time_us, 5_000);
        assert_eq!(queue.depth(), 1); // t=9_000 still queued
        assert_eq!(queue.peek_latest(10_000).unwrap().time_us, 9_000);
        assert_eq!(queue.latest_age_us(10_000), Some(1_000));
    }

    #[test]
    fn depth_limit_drops_oldest_and_counts() {
        let mut queue = InputQueue::new(3);
        for i in 0..10u64 {
            queue.push(sample(i * 1_000, 0.0));
        }
        assert_eq!(queue.depth(), 3);
        assert_eq!(queue.dropped_stale(), 7);
        // Oldest surviving sample is t=7_000.
        assert_eq!(queue.peek_latest(0).map(|s| s.time_us), None);
        assert_eq!(queue.take_latest(100_000).unwrap().time_us, 9_000);
    }

    #[test]
    fn pacer_waits_instead_of_queueing_latency() {
        let pacer = FramePacer::for_refresh_hz(144); // ~6_944 us
        // Frame already in flight, presented 1 ms ago: wait.
        match pacer.plan(1_000, 0, 1) {
            PaceDecision::Wait { us } => {
                assert_eq!(us, 6_944 - 500 - 1_000);
            }
            other => panic!("expected Wait, got {other:?}"),
        }
        // Near the deadline: render now.
        assert_eq!(pacer.plan(6_500, 0, 1), PaceDecision::RenderNow);
        // Nothing queued: always render now.
        assert_eq!(pacer.plan(0, 0, 0), PaceDecision::RenderNow);
        // Queue over the limit after a hitch: drop stale frames.
        assert_eq!(
            pacer.plan(100_000, 0, 4),
            PaceDecision::DropStale { frames: 3 }
        );
    }

    #[test]
    fn latency_estimate_and_refresh_math() {
        assert_eq!(FramePacer::input_latency_us(1_000, 9_000), 8_000);
        assert_eq!(FramePacer::input_latency_us(9_000, 1_000), 0);
        assert_eq!(FramePacer::for_refresh_hz(60).target_frame_us, 16_666);
        assert_eq!(FramePacer::for_refresh_hz(240).target_frame_us, 4_166);
    }
}
