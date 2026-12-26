use tork_input::haptics::TriggerMode;
use tork_input::{
    shape_axis, shape_stick, ActionId, BindError, BindingMap, ConflictPolicy, EventKind,
    HapticPlayer, InputBuffer, InputCode, InputEvent, ResponseCurve, RumbleCurve,
    RumbleKeyframe, ShapingParams, TriggerProfile,
};

const JUMP: ActionId = ActionId(1);
const FIRE: ActionId = ActionId(2);

fn press(action: ActionId, frame: u64) -> InputEvent {
    InputEvent::new(action, EventKind::Pressed, frame)
}

// ---- buffer ----

#[test]
fn buffer_consume_window() {
    let mut buf = InputBuffer::new(16);
    buf.push(press(JUMP, 100));
    // Too early a query with a small window misses... window is
    // "how old may the press be": at frame 110, window 6 -> press
    // at 100 is 10 frames old, expired for this consumer.
    assert!(buf.consume_press(JUMP, 110, 6).is_none());
    // Within window it fires, exactly once.
    assert_eq!(buf.consume_press(JUMP, 105, 6).unwrap().frame, 100);
    assert!(buf.consume_press(JUMP, 105, 6).is_none());
    assert!(!buf.was_pressed(JUMP, 105, 6));
}

#[test]
fn buffer_newest_match_wins_and_kinds_separate() {
    let mut buf = InputBuffer::new(16);
    buf.push(press(JUMP, 100));
    buf.push(InputEvent::new(JUMP, EventKind::Released, 102));
    buf.push(press(JUMP, 104));
    buf.push(press(FIRE, 104));
    assert_eq!(buf.consume_press(JUMP, 105, 10).unwrap().frame, 104);
    assert_eq!(buf.consume_press(JUMP, 105, 10).unwrap().frame, 100);
    // Release is still there, untouched by press consumption.
    assert!(buf
        .consume(JUMP, EventKind::Released, 105, 10)
        .is_some());
    assert!(buf.was_pressed(FIRE, 105, 10));
}

#[test]
fn buffer_ring_overwrites_oldest() {
    let mut buf = InputBuffer::new(4);
    for f in 0..6 {
        buf.push(press(JUMP, f));
    }
    assert_eq!(buf.len(), 4);
    assert_eq!(buf.dropped_count(), 2);
    let frames: Vec<u64> = buf.events().iter().map(|e| e.frame).collect();
    assert_eq!(frames, vec![2, 3, 4, 5]);
}

#[test]
fn buffer_expire_drops_old() {
    let mut buf = InputBuffer::new(16);
    for f in [90, 95, 100, 105] {
        buf.push(press(JUMP, f));
    }
    // At frame 106 with max age 10, cutoff is 96: 90 and 95 expire.
    assert_eq!(buf.expire(106, 10), 2);
    let frames: Vec<u64> = buf.events().iter().map(|e| e.frame).collect();
    assert_eq!(frames, vec![100, 105]);
    // Buffer still works after compaction.
    buf.push(press(FIRE, 106));
    assert!(buf.was_pressed(FIRE, 106, 1));
    assert_eq!(buf.expire(106, 10), 0);
    buf.clear();
    assert!(buf.is_empty());
}

#[test]
fn buffer_future_stamp_counts_as_now() {
    let mut buf = InputBuffer::new(4);
    buf.push(press(JUMP, 200));
    assert!(buf.was_pressed(JUMP, 195, 6));
}

// ---- remap ----

#[test]
fn remap_many_inputs_one_action() {
    let mut map = BindingMap::new();
    map.bind(JUMP, InputCode::Key(32), ConflictPolicy::Reject).unwrap();
    map.bind(JUMP, InputCode::GamepadButton(0), ConflictPolicy::Reject)
        .unwrap();
    assert_eq!(map.inputs_for(JUMP).len(), 2);
    assert_eq!(map.actions_for(InputCode::Key(32)), &[JUMP]);
    assert!(map.conflicts().is_empty());
    // Re-binding the same pair is a no-op.
    map.bind(JUMP, InputCode::Key(32), ConflictPolicy::Reject).unwrap();
    assert_eq!(map.binding_count(), 2);
}

#[test]
fn remap_conflict_policies() {
    let key = InputCode::Key(32);
    // Reject: second action refused, conflict reported.
    let mut map = BindingMap::new();
    map.bind(JUMP, key, ConflictPolicy::Reject).unwrap();
    match map.bind(FIRE, key, ConflictPolicy::Reject) {
        Err(BindError::Conflict(c)) => {
            assert_eq!(c.input, key);
            assert_eq!(c.actions, vec![JUMP]);
        }
        other => panic!("expected conflict, got {other:?}"),
    }
    assert_eq!(map.actions_for(key), &[JUMP]);

    // Steal: input moves to the new action.
    map.bind(FIRE, key, ConflictPolicy::Steal).unwrap();
    assert_eq!(map.actions_for(key), &[FIRE]);
    assert!(map.inputs_for(JUMP).is_empty());

    // AllowShared: both actions, conflict listed for the UI.
    map.bind(JUMP, key, ConflictPolicy::AllowShared).unwrap();
    assert_eq!(map.actions_for(key), &[FIRE, JUMP]);
    assert_eq!(map.conflicts().len(), 1);
    assert_eq!(map.conflicts()[0].actions, vec![FIRE, JUMP]);
}

#[test]
fn remap_unbind_and_reset() {
    let mut map = BindingMap::new();
    map.bind(JUMP, InputCode::Key(32), ConflictPolicy::Reject).unwrap();
    map.bind(JUMP, InputCode::GamepadButton(0), ConflictPolicy::Reject)
        .unwrap();
    map.bind(FIRE, InputCode::MouseButton(0), ConflictPolicy::Reject)
        .unwrap();
    assert!(map.unbind(JUMP, InputCode::Key(32)));
    assert!(!map.unbind(JUMP, InputCode::Key(32)));
    assert_eq!(map.unbind_action(JUMP), 1);
    assert_eq!(map.binding_count(), 1);

    map.reset_to(&[
        (JUMP, InputCode::Key(32)),
        (FIRE, InputCode::MouseButton(0)),
    ]);
    assert_eq!(map.binding_count(), 2);
    assert!(map.is_bound(JUMP, InputCode::Key(32)));
    // Sorted bindings output for settings serialisation.
    let bindings = map.bindings();
    assert_eq!(bindings.len(), 2);
    assert!(bindings[0].0 < bindings[1].0);
}

#[test]
fn axis_input_direction_normalised() {
    assert_eq!(InputCode::axis(1, -5), InputCode::GamepadAxis(1, -1));
    assert_eq!(InputCode::axis(1, 0), InputCode::GamepadAxis(1, 1));
    assert_ne!(InputCode::axis(1, 1), InputCode::axis(1, -1));
}

// ---- haptics ----

#[test]
fn rumble_curve_interpolation() {
    let curve = RumbleCurve::new(
        vec![
            RumbleKeyframe { time: 0.0, low: 0.0, high: 1.0 },
            RumbleKeyframe { time: 1.0, low: 1.0, high: 0.0 },
        ],
        false,
    );
    assert_eq!(curve.duration(), 1.0);
    let mid = curve.sample(0.5);
    assert!((mid.low - 0.5).abs() < 1e-6);
    assert!((mid.high - 0.5).abs() < 1e-6);
    assert_eq!(curve.sample(0.0).high, 1.0);
    // Past the end: silent when not looping.
    assert!(curve.sample(2.0).is_silent());
    // Negative/NaN time reads as 0.
    assert_eq!(curve.sample(-1.0), curve.sample(0.0));
    assert_eq!(curve.sample(f32::NAN), curve.sample(0.0));
}

#[test]
fn rumble_curve_looping_and_clamping() {
    let curve = RumbleCurve::new(
        vec![
            RumbleKeyframe { time: 0.0, low: 2.0, high: -1.0 },
            RumbleKeyframe { time: 2.0, low: 0.0, high: 0.0 },
        ],
        true,
    );
    // Strengths clamped on construction.
    assert_eq!(curve.sample(0.0).low, 1.0);
    assert_eq!(curve.sample(0.0).high, 0.0);
    // Wraps: t=3 is t=1 of the loop.
    assert_eq!(curve.sample(3.0), curve.sample(1.0));
    assert!(RumbleCurve::new(vec![], false).sample(1.0).is_silent());
}

#[test]
fn rumble_pulse_shape() {
    let pulse = RumbleCurve::pulse(0.8, 0.4, 0.05, 0.15);
    assert!((pulse.duration() - 0.2).abs() < 1e-6);
    assert!(pulse.sample(0.0).is_silent());
    assert!((pulse.sample(0.05).low - 0.8).abs() < 1e-6);
    assert!(pulse.sample(0.2).low.abs() < 1e-6);
    assert!(pulse.sample(0.5).is_silent());
}

#[test]
fn haptic_player_mixes_by_max_and_prunes() {
    let mut player = HapticPlayer::new();
    player.play(RumbleCurve::pulse(0.9, 0.1, 0.0, 1.0), 0.0, 1.0);
    player.play(RumbleCurve::pulse(0.2, 0.7, 0.0, 0.5), 0.0, 1.0);
    let s = player.sample(0.0);
    assert!((s.low - 0.9).abs() < 1e-6);
    assert!((s.high - 0.7).abs() < 1e-6);
    // Gain scales.
    let mut player = HapticPlayer::new();
    player.play(RumbleCurve::pulse(1.0, 1.0, 0.0, 1.0), 10.0, 0.5);
    assert!((player.sample(10.0).low - 0.5).abs() < 1e-6);
    // Finished curves prune.
    assert!(player.sample(12.0).is_silent());
    assert_eq!(player.active_count(), 0);
    // stop_all silences immediately.
    player.play(RumbleCurve::pulse(1.0, 1.0, 0.0, 5.0), 20.0, 1.0);
    player.stop_all();
    assert!(player.sample(20.0).is_silent());
}

#[test]
fn trigger_profiles() {
    let feedback = TriggerProfile::from_mode(TriggerMode::Feedback {
        position: 0.3,
        strength: 0.8,
    });
    assert_eq!(feedback.resistance_at(0.0), 0.0);
    assert_eq!(feedback.resistance_at(0.29), 0.0);
    assert_eq!(feedback.resistance_at(0.3), 0.8);
    assert_eq!(feedback.resistance_at(1.0), 0.8);

    let weapon = TriggerProfile::from_mode(TriggerMode::Weapon {
        start: 0.2,
        end: 0.5,
        strength: 1.0,
    });
    assert_eq!(weapon.resistance_at(0.1), 0.0);
    assert_eq!(weapon.resistance_at(0.35), 1.0);
    assert_eq!(weapon.resistance_at(0.5), 0.0); // break point: free
    assert_eq!(weapon.resistance_at(0.9), 0.0);

    let off = TriggerProfile::from_mode(TriggerMode::Off);
    assert_eq!(off.resistance_at(0.7), 0.0);

    // Custom ramp interpolates; out-of-range pull clamps.
    let ramp = TriggerProfile::custom(vec![(0.0, 0.0), (1.0, 1.0)]);
    assert!((ramp.resistance_at(0.25) - 0.25).abs() < 1e-6);
    assert_eq!(ramp.resistance_at(2.0), 1.0);
    assert_eq!(ramp.resistance_at(f32::NAN), 0.0);
}

// ---- shaping ----

#[test]
fn shaping_deadzone_and_rescale() {
    let p = ShapingParams {
        deadzone: 0.2,
        saturation: 1.0,
        curve: ResponseCurve::Linear,
    };
    assert_eq!(shape_axis(0.1, &p), 0.0);
    assert_eq!(shape_axis(0.2, &p), 0.0);
    assert_eq!(shape_axis(1.0, &p), 1.0);
    assert_eq!(shape_axis(-1.0, &p), -1.0);
    // Midpoint of remaining travel maps to 0.5.
    assert!((shape_axis(0.6, &p) - 0.5).abs() < 1e-6);
    assert!((shape_axis(-0.6, &p) + 0.5).abs() < 1e-6);
    // Saturation: full deflection reached early.
    let p2 = ShapingParams { saturation: 0.8, ..p };
    assert_eq!(shape_axis(0.8, &p2), 1.0);
    assert_eq!(shape_axis(0.95, &p2), 1.0);
}

#[test]
fn shaping_curves() {
    assert_eq!(ResponseCurve::Quadratic.apply(0.5), 0.25);
    assert_eq!(ResponseCurve::Cubic.apply(0.5), 0.125);
    assert!((ResponseCurve::Power(2.0).apply(0.5) - 0.25).abs() < 1e-6);
    // Exponent below 1 boosts small inputs.
    assert!(ResponseCurve::Power(0.5).apply(0.25) > 0.25);
    assert_eq!(ResponseCurve::Linear.apply(2.0), 1.0);
    assert_eq!(ResponseCurve::Linear.apply(f32::NAN), 0.0);
}

#[test]
fn shaping_stick_radial_preserves_direction() {
    let p = ShapingParams {
        deadzone: 0.2,
        saturation: 1.0,
        curve: ResponseCurve::Linear,
    };
    // Inside radial deadzone: zero even though each axis is small.
    assert_eq!(shape_stick(0.1, 0.1, &p), (0.0, 0.0));
    // Diagonal at magnitude 1: direction kept, magnitude 1.
    let d = std::f32::consts::FRAC_1_SQRT_2;
    let (x, y) = shape_stick(d, d, &p);
    assert!((x - d).abs() < 1e-6 && (y - d).abs() < 1e-6);
    // Half deflection along +x: magnitude rescaled (0.5-0.2)/0.8.
    let (x, y) = shape_stick(0.5, 0.0, &p);
    assert!((x - 0.375).abs() < 1e-6 && y == 0.0);
    // NaN in, zero out.
    assert_eq!(shape_stick(f32::NAN, 0.5, &p), (0.0, 0.0));
    assert_eq!(shape_axis(f32::NAN, &p), 0.0);
}

#[test]
fn shaping_params_sanitised() {
    // Inverted deadzone/saturation and NaNs never produce NaN out.
    let p = ShapingParams {
        deadzone: 0.8,
        saturation: 0.3,
        curve: ResponseCurve::Linear,
    };
    let v = shape_axis(0.9, &p);
    assert!(v.is_finite() && (0.0..=1.0).contains(&v));
    let p = ShapingParams {
        deadzone: f32::NAN,
        saturation: f32::NAN,
        curve: ResponseCurve::Power(f32::NAN),
    };
    assert!(shape_axis(0.5, &p).is_finite());
}
