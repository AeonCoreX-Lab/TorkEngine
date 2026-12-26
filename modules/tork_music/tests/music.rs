use tork_music::*;

fn mixer() -> StemMixer {
    StemMixer::new(vec![
        Stem::new("pad", 0.0, 0.2, 0.8),
        Stem::new("bass", 0.25, 0.5, 0.9),
        Stem::new("drums", 0.5, 0.75, 1.0),
        Stem::new("choir", 0.8, 1.0, 0.7),
    ])
}

#[test]
fn transport_quantizes_to_beat_bar_phrase() {
    let mut t = Transport::new(120.0, 4); // 0.5 s per beat
    t.advance(0.75); // 1.5 beats
    assert_eq!(t.beat_in_bar(), 1);
    assert_eq!(t.quantize_target(Quantize::NextBeat), 2.0);
    assert_eq!(t.quantize_target(Quantize::NextBar), 4.0);
    assert_eq!(t.quantize_target(Quantize::NextPhrase(4)), 16.0);
    assert!((t.seconds_until(Quantize::NextBar) - 1.25).abs() < 1e-9);
    assert_eq!(t.quantize_target(Quantize::Immediate), t.beat_pos);
}

#[test]
fn stems_fade_in_by_intensity() {
    let m = mixer();
    assert!(m.stems[0].target_gain(0.0) == 0.0);
    assert!(m.stems[0].target_gain(0.2) > 0.79);
    assert_eq!(m.stems[2].target_gain(0.4), 0.0, "drums silent at low intensity");
    assert!(m.stems[2].target_gain(0.9) > 0.99);
    assert_eq!(m.stems[3].target_gain(0.7), 0.0);
    // Monotonic in intensity.
    let mut prev = -1.0;
    for i in 0..=10 {
        let g = m.stems[1].target_gain(i as f32 / 10.0);
        assert!(g >= prev);
        prev = g;
    }
}

#[test]
fn intensity_attacks_fast_releases_slow() {
    let mut m = mixer();
    m.set_intensity(1.0);
    m.update(0.5);
    let risen = m.intensity;
    assert!(risen > 0.35, "fast attack: {risen}");
    m.set_intensity(0.0);
    m.update(0.5);
    let fallen = risen - m.intensity;
    assert!(fallen < risen * 0.5, "slow release: fell {fallen}");
    // Settle at full: most stems audible.
    m.set_intensity(1.0);
    for _ in 0..100 {
        m.update(0.1);
    }
    assert_eq!(m.audible_stems(), 4);
    m.set_intensity(0.0);
    for _ in 0..200 {
        m.update(0.1);
    }
    assert_eq!(m.audible_stems(), 0);
}

#[test]
fn state_transition_waits_for_bar() {
    let mut engine = MusicEngine::new(120.0, 4, mixer());
    engine.update(0.6); // beat 1.2, mid-bar
    engine.request_state(MusicState::Combat, Quantize::NextBar);
    assert_eq!(engine.pending_state(), Some(MusicState::Combat));
    let (ev, _) = engine.update(0.5); // beat 2.2 — not yet
    assert_eq!(ev.transitioned_to, None);
    assert_eq!(engine.state, MusicState::Explore);
    let (ev, _) = engine.update(1.0); // beat 4.2 — crossed the bar
    assert_eq!(ev.transitioned_to, Some(MusicState::Combat));
    assert_eq!(engine.state, MusicState::Combat);
    assert!(engine.mixer.target_intensity > 0.8);
}

#[test]
fn stinger_quantizes_cools_down_and_ducks() {
    let mut engine = MusicEngine::new(120.0, 4, mixer());
    engine.mixer.set_intensity(0.5);
    for _ in 0..20 {
        engine.update(0.1);
    }
    let gains_before: f32 = engine.output_gains().iter().map(|(_, g)| g).sum();
    let mut sting = Stinger::new("discovery", Quantize::NextBeat);
    let at = engine.trigger_stinger(&mut sting).unwrap();
    assert!(at > engine.transport.beat_pos);
    assert!(engine.trigger_stinger(&mut sting).is_none(), "cooldown blocks retrigger");
    // Advance past the beat: stinger fires and stems duck.
    let mut fired = Vec::new();
    for _ in 0..10 {
        let (_, f) = engine.update(0.1);
        fired.extend(f);
        if !fired.is_empty() {
            break;
        }
    }
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].name, "discovery");
    let gains_ducked: f32 = engine.output_gains().iter().map(|(_, g)| g).sum();
    assert!(gains_ducked < gains_before, "ducked {gains_ducked} < {gains_before}");
}

#[test]
fn biquad_lowpass_attenuates_highs_passes_dc() {
    let sr = 48_000.0;
    // DC through a lowpass settles at the DC level.
    let mut lp = Biquad::new(BiquadKind::LowPass, 1000.0, 0.707, 0.0, sr);
    let mut dc = vec![0.5f32; 4800];
    for s in &mut dc {
        *s = lp.process_sample(*s);
    }
    assert!((dc[4799] - 0.5).abs() < 0.01, "DC passed: {}", dc[4799]);
    // 12 kHz sine through 1 kHz lowpass is strongly attenuated.
    let sine: Vec<f32> = (0..4800)
        .map(|i| (2.0 * std::f32::consts::PI * 12_000.0 * i as f32 / sr).sin())
        .collect();
    let mut lp2 = Biquad::new(BiquadKind::LowPass, 1000.0, 0.707, 0.0, sr);
    let out: Vec<f32> = sine.iter().map(|&s| lp2.process_sample(s)).collect();
    assert!(rms(&out[2400..]) < rms(&sine[2400..]) * 0.1);
    // Highpass blocks DC.
    let mut hp = Biquad::new(BiquadKind::HighPass, 1000.0, 0.707, 0.0, sr);
    let mut last = 0.0;
    for _ in 0..4800 {
        last = hp.process_sample(0.5);
    }
    assert!(last.abs() < 0.01, "DC blocked: {last}");
}

#[test]
fn compressor_reduces_loud_passes_quiet() {
    let sr = 48_000.0;
    let mut comp = Compressor::new(-20.0, 4.0, 1.0, 100.0);
    let mut loud = vec![0.9f32; 4800];
    for s in &mut loud {
        *s = comp.process_sample(*s, sr);
    }
    assert!(comp.gain_reduction_db() > 5.0, "GR: {}", comp.gain_reduction_db());
    assert!(loud[4799] < 0.5, "loud signal pulled down: {}", loud[4799]);
    let mut comp2 = Compressor::new(-20.0, 4.0, 1.0, 100.0);
    let mut quiet_out = 0.0;
    for _ in 0..4800 {
        quiet_out = comp2.process_sample(0.01, sr);
    }
    assert!((quiet_out - 0.01).abs() < 0.001, "quiet untouched");
}

#[test]
fn dsp_chain_gain_and_db_helpers() {
    assert!((db_to_gain(0.0) - 1.0).abs() < 1e-6);
    assert!((gain_to_db(0.5) + 6.02).abs() < 0.01);
    let mut chain = DspChain::new(48_000.0);
    chain.push(DspNode::Gain(0.5));
    chain.push(DspNode::Gain(0.5));
    let mut samples = vec![1.0f32, -1.0, 0.4];
    chain.process(&mut samples);
    assert_eq!(samples, vec![0.25, -0.25, 0.1]);
}
