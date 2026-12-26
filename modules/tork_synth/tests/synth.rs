use tork_synth::*;

#[test]
fn sine_renders_non_silent_and_bounded() {
    let mut s = Synth::new(48_000.0);
    s.note_on(Waveform::Sine, 440.0, 0.8, Adsr::default());
    let mut buf = vec![0.0f32; 48_000];
    s.render(&mut buf);
    let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.3 && peak <= 1.0, "peak {peak}");
}

#[test]
fn envelope_releases_to_done() {
    let mut s = Synth::new(48_000.0);
    let v = s.note_on(Waveform::Saw, 220.0, 0.5, Adsr::default());
    let mut buf = vec![0.0f32; 4_800];
    s.render(&mut buf);
    s.note_off(v);
    let mut buf2 = vec![0.0f32; 48_000];
    s.render(&mut buf2);
    assert_eq!(s.active_voices(), 0);
    let tail = buf2[40_000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(tail < 1e-3, "tail {tail}");
}

#[test]
fn noise_is_deterministic_per_seed() {
    let render = || {
        let mut v = Voice::new(Waveform::Noise, 0.0, 1.0, Adsr { attack_s: 0.0001, decay_s: 0.0001, sustain: 1.0, release_s: 0.1 }, 42);
        let mut buf = vec![0.0f32; 1_000];
        v.render(&mut buf, 48_000.0);
        buf
    };
    assert_eq!(render(), render());
}

#[test]
fn lowpass_attenuates_high_frequency() {
    let energy = |cutoff: f32| {
        let mut s = Synth::new(48_000.0);
        s.set_filter(cutoff, 0.707);
        s.note_on(Waveform::Square, 8_000.0, 0.8, Adsr { attack_s: 0.001, decay_s: 0.001, sustain: 1.0, release_s: 0.1 });
        let mut buf = vec![0.0f32; 48_000];
        s.render(&mut buf);
        buf.iter().map(|v| v * v).sum::<f32>()
    };
    assert!(energy(500.0) < energy(15_000.0) * 0.2);
}

#[test]
fn delay_produces_echo_after_note() {
    let mut s = Synth::new(48_000.0);
    s.set_delay(0.25, 0.5, 0.8);
    let v = s.note_on(Waveform::Sine, 440.0, 0.8, Adsr { attack_s: 0.001, decay_s: 0.01, sustain: 0.0, release_s: 0.01 });
    let mut buf = vec![0.0f32; 48_000];
    s.render(&mut buf);
    s.note_off(v);
    // Echo energy in second quarter should be non-trivial.
    let echo: f32 = buf[12_000..24_000].iter().map(|x| x.abs()).sum();
    assert!(echo > 1.0, "echo {echo}");
}

#[test]
fn midi_conversion() {
    assert!((midi_to_hz(69) - 440.0).abs() < 0.01);
    assert!((midi_to_hz(81) - 880.0).abs() < 0.1);
}

#[test]
fn polyphony_many_voices_bounded() {
    let mut s = Synth::new(48_000.0);
    for n in 0..64u8 {
        s.note_on(Waveform::Saw, midi_to_hz(40 + n % 40), 0.3, Adsr::default());
    }
    let mut buf = vec![0.0f32; 4_800];
    s.render(&mut buf);
    assert!(buf.iter().all(|v| v.abs() <= 1.0));
    assert_eq!(s.active_voices(), 64);
}
