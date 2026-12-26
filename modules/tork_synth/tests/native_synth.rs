//! Native libpd/SoLoud smoke tests; each cfg-gated on its
//! feature, linked against pinned source builds in CI.

#[cfg(feature = "libpd-ffi")]
#[test]
fn libpd_patch_renders_sine() {
    use tork_synth::pd_ffi::Pd;
    let dir = std::env::temp_dir().join(format!("tork-pd-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Minimal patch: 440 Hz oscillator -> dac, gain via receive.
    std::fs::write(
        dir.join("smoke.pd"),
        "#N canvas 0 0 450 300 12;\n\
         #X obj 50 50 osc~ 440;\n\
         #X obj 50 100 *~ 0.5;\n\
         #X obj 50 150 dac~;\n\
         #X connect 0 0 1 0;\n\
         #X connect 1 0 2 0;\n\
         #X connect 1 0 2 1;\n",
    )
    .unwrap();
    let mut pd = Pd::open(&dir, "smoke.pd", 48_000, 2).unwrap();
    let block = pd.block_size();
    assert_eq!(block, 64);
    let mut out = vec![0.0f32; block * 2 * 100];
    pd.render(&mut out).unwrap();
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(peak > 0.3 && peak <= 0.51, "pd peak {peak}");
    println!("LIBPD_NATIVE_OK peak={peak:.3} block={block}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "soloud-ffi")]
#[test]
fn soloud_mixes_loaded_wav() {
    use tork_synth::soloud_ffi::{Sample, SoloudEngine};
    // Build a 0.25 s 440 Hz mono 16-bit WAV in memory.
    let rate = 48_000u32;
    let frames = rate / 4;
    let mut wav: Vec<u8> = Vec::new();
    let data_len = frames * 2;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let s = (t * 440.0 * std::f32::consts::TAU).sin() * 0.5;
        wav.extend_from_slice(&((s * i16::MAX as f32) as i16).to_le_bytes());
    }
    eprintln!("CP engine"); let mut engine = SoloudEngine::new(rate, 2).unwrap(); eprintln!("CP engine ok");
    let sample = Sample::load_mem(wav).unwrap(); eprintln!("CP sample ok");
    let voice = engine.play(&sample); eprintln!("CP play {voice}");
    assert_ne!(voice, 0);
    let mut out = vec![0.0f32; 4096 * 2];
    engine.mix(&mut out); eprintln!("CP mix ok");
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(peak > 0.2, "soloud peak {peak}");
    println!("SOLOUD_NATIVE_OK peak={peak:.3} voice={voice}");
}
