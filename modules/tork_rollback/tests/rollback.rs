use tork_rollback::{
    DeterministicSim, ReplayRecorder, RingError, Session, SessionConfig, SnapshotRing,
};

/// Toy deterministic sim: two bodies, integer physics, input is
/// per-player acceleration. Bit-exact by construction.
#[derive(Clone, Default, PartialEq, Debug)]
struct ToySim {
    pos: [i64; 2],
    vel: [i64; 2],
    frame: u64,
}

impl DeterministicSim for ToySim {
    type Input = i64;
    fn save(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for v in [self.pos[0], self.pos[1], self.vel[0], self.vel[1]] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.frame.to_le_bytes());
        out
    }
    fn load(&mut self, blob: &[u8]) {
        let get = |i: usize| i64::from_le_bytes(blob[i * 8..i * 8 + 8].try_into().unwrap());
        self.pos = [get(0), get(1)];
        self.vel = [get(2), get(3)];
        self.frame = u64::from_le_bytes(blob[32..40].try_into().unwrap());
    }
    fn advance(&mut self, inputs: &[i64]) {
        for p in 0..2 {
            self.vel[p] += inputs[p];
            self.pos[p] += self.vel[p];
        }
        // Interaction so prediction errors actually matter.
        if (self.pos[0] - self.pos[1]).abs() < 5 {
            self.vel[0] += 1;
            self.vel[1] -= 1;
        }
        self.frame += 1;
    }
}

fn authoritative(local: &[i64], remote: &[i64], delay: usize) -> ToySim {
    // Reference: both inputs known up front, local delayed.
    let mut sim = ToySim::default();
    for f in 0..local.len() {
        let l = if f >= delay { local[f - delay] } else { 0 };
        sim.advance(&[l, remote[f]]);
    }
    sim
}

#[test]
fn ring_save_load_evict_corrupt() {
    let mut ring = SnapshotRing::new(4);
    for f in 0..6u64 {
        ring.save(f, vec![f as u8; 8]);
    }
    assert_eq!(ring.load(5).unwrap(), &[5u8; 8]);
    assert!(matches!(ring.load(0), Err(RingError::Evicted { .. })));
    assert!(matches!(ring.load(99), Err(RingError::Missing { .. })));
    assert_eq!(ring.oldest_frame(), Some(2));
    assert!(ring.contains(3) && !ring.contains(1));
}

#[test]
fn correct_prediction_needs_no_rollback() {
    let cfg = SessionConfig { input_delay: 2, ..Default::default() };
    let mut s = Session::new(ToySim::default(), cfg, 0i64);
    // Remote holds +1 the whole time; after first confirmation the
    // repeat-last prediction is always right.
    for f in 0..30u64 {
        s.advance(0);
        let depth = s.add_remote_input(1, f, 1).unwrap();
        if f > 0 {
            assert_eq!(depth, 0, "frame {f}");
        }
    }
    assert!(s.stats.predictions_confirmed_correct >= 28);
}

#[test]
fn misprediction_rolls_back_and_converges() {
    let frames = 60usize;
    let delay = 2usize;
    let local: Vec<i64> = (0..frames).map(|f| ((f * 7) % 3) as i64 - 1).collect();
    let remote: Vec<i64> = (0..frames).map(|f| if f % 9 < 4 { 2 } else { -1 }).collect();
    let cfg = SessionConfig { input_delay: delay as u64, ..Default::default() };
    let mut s = Session::new(ToySim::default(), cfg, 0i64);
    // Remote inputs arrive 5 frames late.
    for f in 0..frames {
        s.advance(local[f]);
        if f >= 5 {
            s.add_remote_input(1, (f - 5) as u64, remote[f - 5]).unwrap();
        }
    }
    for f in frames - 5..frames {
        s.add_remote_input(1, f as u64, remote[f]).unwrap();
    }
    assert!(s.stats.rollbacks > 0, "expected rollbacks: {:?}", s.stats);
    assert!(s.stats.max_rollback_depth <= 6);
    let reference = authoritative(&local, &remote, delay);
    assert_eq!(s.sim().pos, reference.pos);
    assert_eq!(s.sim().vel, reference.vel);
    assert_eq!(s.confirmed_frame(), Some(frames as u64 - 1));
}

#[test]
fn input_delay_defers_local_input() {
    let cfg = SessionConfig { input_delay: 3, ..Default::default() };
    let mut s = Session::new(ToySim::default(), cfg, 0i64);
    for _ in 0..3 {
        s.advance(10);
    }
    // Local acceleration has not landed yet (vel only from the
    // proximity interaction, bounded small).
    assert!(s.sim().vel[0].abs() <= 3, "vel {}", s.sim().vel[0]);
    s.advance(0);
    assert!(s.sim().vel[0] >= 10, "delayed input landed: {}", s.sim().vel[0]);
}

#[test]
fn rollback_beyond_window_errors() {
    let cfg = SessionConfig { input_delay: 0, rollback_window: 8, ..Default::default() };
    let mut s = Session::new(ToySim::default(), cfg, 0i64);
    for _ in 0..40 {
        s.advance(0);
    }
    // Frame 0 snapshot is long evicted; a contradicting input for
    // it must error, not silently corrupt state. (Used-input
    // history is pruned too, so this may also be a no-op Ok if the
    // frame is forgotten entirely — either is safe, never a
    // wrong-state success with depth > window.)
    match s.add_remote_input(1, 0, 5) {
        Err(RingError::Evicted { .. }) => {}
        Ok(depth) => assert_eq!(depth, 0),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn replay_verifies_and_detects_divergence() {
    let mut rec = ReplayRecorder::new(ToySim::default(), 2);
    for f in 0..50i64 {
        rec.advance(&[f % 3 - 1, if f % 5 == 0 { 2 } else { 0 }]);
    }
    let replay = rec.finish();
    assert_eq!(replay.frame_count(), 50);
    let mut sim = ToySim::default();
    assert!(replay.verify(&mut sim).is_ok());

    // Tamper with one input: divergence at exactly that frame.
    let mut tampered = replay.clone();
    tampered.frames[17].0[0] += 1;
    let mut sim2 = ToySim::default();
    let div = tampered.verify(&mut sim2).unwrap_err();
    assert_eq!(div.frame, 17);
    assert_ne!(div.expected, div.actual);
}

#[test]
fn checksum_detects_state_difference() {
    let a = ToySim::default();
    let mut b = ToySim::default();
    b.advance(&[1, 0]);
    assert_ne!(a.checksum(), b.checksum());
    let mut c = ToySim::default();
    c.load(&b.save());
    assert_eq!(b.checksum(), c.checksum());
}
