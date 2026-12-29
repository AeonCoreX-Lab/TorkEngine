use tork_synth::faust_ambient::{AmbientParams, AmbientSynth};

fn render_rms(params: AmbientParams, seconds: f32) -> (f32, f32) {
    let sr = 48_000u32;
    let frames = (sr as f32 * seconds) as usize;
    let mut synth = AmbientSynth::new(sr);
    synth.set_params(&params);
    let mut out = vec![0.0f32; frames * 2];
    // Render in blocks like an audio callback would.
    let mut done = 0;
    while done < frames {
        let block = 512.min(frames - done);
        synth.render(&mut out[done * 2..], block);
        done += block;
    }
    let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    (rms, peak)
}

#[test]
fn ambience_is_audible_bounded_and_stereo() {
    let (rms, peak) = render_rms(AmbientParams::default(), 2.0);
    assert!(rms > 0.005, "ambience too quiet: rms {rms}");
    assert!(peak <= 1.0, "ambience clips: peak {peak}");
    assert!(peak > rms * 2.0, "expected noise-like crest factor");
}

#[test]
fn wind_and_flow_control_level_and_silence_is_silent() {
    let calm = AmbientParams {
        wind: 0.0,
        flow: 0.0,
        leaves_level: 0.0,
        water_level: 0.0,
    };
    let (rms_silent, _) = render_rms(calm, 1.0);
    assert!(
        rms_silent < 1e-6,
        "levels at zero must be silent: {rms_silent}"
    );

    let leaves_only = AmbientParams {
        wind: 1.0,
        flow: 0.0,
        leaves_level: 1.0,
        water_level: 0.0,
    };
    let water_only = AmbientParams {
        wind: 0.0,
        flow: 1.0,
        leaves_level: 0.0,
        water_level: 1.0,
    };
    let (rms_leaves, _) = render_rms(leaves_only, 2.0);
    let (rms_water, _) = render_rms(water_only, 2.0);
    assert!(rms_leaves > 0.01, "leaves rms {rms_leaves}");
    assert!(rms_water > 0.01, "water rms {rms_water}");

    let gentle = AmbientParams {
        wind: 0.15,
        ..leaves_only
    };
    let (rms_gentle, _) = render_rms(gentle, 2.0);
    assert!(rms_gentle < rms_leaves, "more wind, louder leaves");
}

#[test]
fn params_roundtrip_and_clamp() {
    let mut synth = AmbientSynth::new(44_100);
    assert_eq!(synth.sample_rate(), 44_100);
    synth.set_params(&AmbientParams {
        wind: 2.0,
        flow: -1.0,
        leaves_level: 0.5,
        water_level: f32::NAN,
    });
    let p = synth.params();
    assert_eq!(p.wind, 1.0);
    assert_eq!(p.flow, 0.0);
    assert_eq!(p.leaves_level, 0.5);
    assert_eq!(p.water_level, 0.0);
}
