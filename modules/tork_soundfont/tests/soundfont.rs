use tork_soundfont::{available, MidiEvent, Scheduler};

#[test]
fn scheduler_orders_by_frame_then_insertion() {
    let mut s = Scheduler::new();
    s.note(100, 50, 0, 60, 100);
    s.push(0, MidiEvent::ProgramChange { channel: 0, program: 0 });
    s.push(100, MidiEvent::NoteOn { channel: 0, key: 64, velocity: 90 });
    let ordered = s.ordered();
    assert_eq!(ordered.len(), 4);
    assert_eq!(ordered[0].at_frame, 0);
    // Same frame: insertion order kept (note 60 before note 64).
    assert_eq!(ordered[1].event, MidiEvent::NoteOn { channel: 0, key: 60, velocity: 100 });
    assert_eq!(ordered[2].event, MidiEvent::NoteOn { channel: 0, key: 64, velocity: 90 });
    assert_eq!(ordered[3].event, MidiEvent::NoteOff { channel: 0, key: 60 });
    assert_eq!(s.end_frame(), 150);
}

#[test]
fn scheduler_clamps_to_midi_ranges() {
    let mut s = Scheduler::new();
    s.push(0, MidiEvent::NoteOn { channel: 99, key: 200, velocity: 0 });
    assert_eq!(
        s.ordered()[0].event,
        MidiEvent::NoteOn { channel: 15, key: 127, velocity: 1 }
    );
}

#[test]
fn feature_gate_is_honest() {
    // Default build: native path off, typed error, no fake audio.
    if !available() {
        let err = tork_soundfont::fluid_ffi::FluidSynth::new(48_000).err();
        assert_eq!(err, Some(tork_soundfont::fluid_ffi::FluidError::NotEnabled));
        assert_eq!(tork_soundfont::fluid_ffi::FluidSynth::version(), None);
    }
}

/// Native proof: renders a real SoundFont note to memory.
/// CI installs libfluidsynth + a GM SoundFont and sets
/// TORK_TEST_SOUNDFONT; the SoundFont itself is a test asset
/// only and is never redistributed by this repo.
#[cfg(feature = "fluidsynth-ffi")]
#[test]
fn fluidsynth_renders_soundfont_note() {
    use std::path::PathBuf;
    use tork_soundfont::fluid_ffi::FluidSynth;
    let sf2 = std::env::var("TORK_TEST_SOUNDFONT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/usr/share/sounds/sf2/FluidR3_GM.sf2"));
    let mut synth = FluidSynth::new(48_000).expect("fluidsynth init");
    let version = FluidSynth::version().expect("version string");
    synth.load_soundfont(&sf2).expect("load soundfont");
    let mut score = Scheduler::new();
    score.push(0, MidiEvent::ProgramChange { channel: 0, program: 0 });
    score.note(0, 24_000, 0, 60, 110); // middle C, 0.5 s
    score.note(12_000, 24_000, 0, 67, 110); // G above, overlapping
    let out = synth.render_score(&score, 24_000).expect("render");
    assert_eq!(out.len(), (36_000 + 24_000) * 2);
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    let energy: f32 = out.iter().map(|s| s * s).sum();
    assert!(peak > 0.01 && peak <= 1.5, "peak {peak}");
    assert!(energy > 0.1, "energy {energy}");
    println!("FLUIDSYNTH_NATIVE_OK version={version} peak={peak:.3} energy={energy:.1}");
}
