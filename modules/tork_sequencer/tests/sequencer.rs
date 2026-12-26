use tork_sequencer::*;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn demo_timeline(mode: PlayMode) -> Timeline {
    let mut tl = Timeline::new(4.0, mode);
    tl.camera_track.add_cut(CameraCut::new(0.0, "wide"));
    tl.camera_track.add_cut(CameraCut::new(2.0, "closeup").with_blend(0.5));
    let mut hero = TransformTrack::new("hero");
    hero.add_key(TransformKey::new(0.0, Transform::from_position(Vec3::new(0.0, 0.0, 0.0))));
    hero.add_key(
        TransformKey::new(2.0, Transform::from_position(Vec3::new(4.0, 2.0, 0.0)))
            .with_easing(Easing::EaseInQuad),
    );
    hero.add_key(TransformKey::new(4.0, Transform::from_position(Vec3::new(4.0, 6.0, 0.0))));
    tl.transform_tracks.push(hero);
    let mut smile = BlendshapeTrack::new("hero", "smile");
    smile.add_key(FloatKey::new(0.0, 0.0).with_easing(Easing::SmoothStep));
    smile.add_key(FloatKey::new(2.0, 1.0));
    tl.blendshape_tracks.push(smile);
    tl.audio_track.add_cue(AudioCue::new(0.0, "sting"));
    tl.audio_track.add_cue(AudioCue::new(1.0, "footstep"));
    tl.event_track.add_marker(EventMarker::particle(1.0, "dust"));
    tl.event_track.add_marker(EventMarker::new(3.0, "door_open"));
    tl
}

#[test]
fn transform_interpolation_and_hold_outside_range() {
    let tl = demo_timeline(PlayMode::Clamp);
    let mid = tl.sample(1.0).transforms[0].1.position;
    assert!(approx(mid.x, 2.0) && approx(mid.y, 1.0), "mid {mid:?}");
    assert!(approx(tl.sample(-5.0).transforms[0].1.position.x, 0.0));
    let end = tl.sample(99.0).transforms[0].1.position;
    assert!(approx(end.x, 4.0) && approx(end.y, 6.0));
}

#[test]
fn easing_shapes_segment() {
    // EaseInQuad on segment 2..4: at u=0.5 eased value is 0.25.
    let tl = demo_timeline(PlayMode::Clamp);
    let p = tl.sample(3.0).transforms[0].1.position;
    assert!(approx(p.y, 2.0 + 4.0 * 0.25), "y={}", p.y);
    assert!(approx(Easing::EaseInOutCubic.apply(0.5), 0.5));
    assert!(approx(Easing::Step.apply(0.99), 0.0));
    assert!(approx(Easing::EaseOutQuad.apply(1.0), 1.0));
    // Blendshape smoothstep midpoint is 0.5, quarter point is below linear.
    assert!(approx(tl.sample(1.0).blendshapes[0].2, 0.5));
    assert!(tl.sample(0.5).blendshapes[0].2 < 0.25);
}

#[test]
fn rotation_slerp_halfway() {
    let mut track = TransformTrack::new("cam");
    let rot = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), std::f32::consts::PI);
    track.add_key(TransformKey::new(0.0, Transform::default()));
    track.add_key(TransformKey::new(
        1.0,
        Transform { rotation: rot, ..Transform::default() },
    ));
    let half = track.sample(0.5).unwrap().rotation;
    // 90 degrees about Y: |y| = sin(45°), w = cos(45°).
    assert!(approx(half.y.abs(), std::f32::consts::FRAC_1_SQRT_2));
    assert!(approx(half.w.abs(), std::f32::consts::FRAC_1_SQRT_2));
}

#[test]
fn camera_cut_selection_and_blend() {
    let tl = demo_timeline(PlayMode::Clamp);
    assert_eq!(tl.sample(0.0).camera.unwrap().camera_id, "wide");
    assert_eq!(tl.sample(1.99).camera.unwrap().camera_id, "wide");
    let fading = tl.sample(2.25).camera.unwrap();
    assert_eq!(fading.camera_id, "closeup");
    assert_eq!(fading.previous_camera_id.as_deref(), Some("wide"));
    assert!(approx(fading.blend, 0.5));
    let done = tl.sample(3.0).camera.unwrap();
    assert_eq!(done.camera_id, "closeup");
    assert!(done.previous_camera_id.is_none() && approx(done.blend, 1.0));
}

#[test]
fn events_in_range_exactly_once_and_ordered() {
    let tl = demo_timeline(PlayMode::Clamp);
    // (0, 2] excludes the t=0 sting, includes both t=1 items, audio first.
    let fired = tl.events_between(0.0, 2.0);
    assert_eq!(fired.len(), 2);
    assert!(matches!(&fired[0], FiredEvent::Audio(c) if c.clip_id == "footstep"));
    assert!(matches!(&fired[1], FiredEvent::Marker(m) if m.name == "dust"));
    // Chained steps never double-fire the boundary event at t=1.
    let mut all = tl.events_between(0.0, 1.0);
    all.extend(tl.events_between(1.0, 4.0));
    let names: Vec<f32> = all.iter().map(|e| e.time()).collect();
    assert_eq!(names, vec![1.0, 1.0, 3.0]);
    // Reverse / scrub fires nothing.
    assert!(tl.events_between(3.0, 1.0).is_empty());
}

#[test]
fn player_fires_start_cue_and_stops_at_end_in_clamp() {
    let mut player = Player::new(demo_timeline(PlayMode::Clamp));
    player.play();
    let first = player.advance(0.5);
    assert!(matches!(&first[0], FiredEvent::Audio(c) if c.clip_id == "sting"));
    let rest = player.advance(10.0);
    assert_eq!(rest.len(), 3);
    assert!(player.is_finished() && !player.playing);
    assert!(approx(player.sample().time, 4.0));
}

#[test]
fn loop_wrap_sampling_and_events() {
    let tl = demo_timeline(PlayMode::Loop);
    // Sampling wraps: t=5 is t=1 of the next loop.
    assert!(approx(tl.sample(5.0).time, 1.0));
    assert!(approx(tl.sample(5.0).transforms[0].1.position.x, 2.0));
    assert_eq!(tl.sample(6.5).camera.unwrap().camera_id, "closeup"); // 6.5 mod 4 = 2.5
}

#[test]
fn loop_events_fire_each_wrap() {
    let tl = demo_timeline(PlayMode::Loop);
    // From 3.5 to 5.5 crosses the wrap: door_open was before 3.5,
    // sting (t=0 of next loop = 4.0) and footstep/dust (5.0) fire.
    let fired = tl.events_between(3.5, 5.5);
    let times: Vec<f32> = fired.iter().map(|e| e.time()).collect();
    assert_eq!(times, vec![0.0, 1.0, 1.0]);
    // Two full loops from just after 0: each cue fires twice.
    let fired = tl.events_between(0.0, 8.0);
    assert_eq!(fired.len(), 8);
}

#[test]
fn ping_pong_sampling() {
    let tl = demo_timeline(PlayMode::PingPong);
    assert!(approx(tl.normalize_time(5.0), 3.0));
    assert!(approx(tl.normalize_time(8.0), 0.0));
    assert!(approx(tl.normalize_time(9.0), 1.0));
}

#[test]
fn rekeying_same_time_replaces_and_unsorted_insert_sorts() {
    let mut track = BlendshapeTrack::new("hero", "blink");
    track.add_key(FloatKey::new(2.0, 1.0));
    track.add_key(FloatKey::new(0.0, 0.0));
    track.add_key(FloatKey::new(2.0, 0.5)); // replaces
    assert_eq!(track.keys().len(), 2);
    assert!(approx(track.sample(2.0).unwrap(), 0.5));
    assert!(approx(track.sample(1.0).unwrap(), 0.25));
}
