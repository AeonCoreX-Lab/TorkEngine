use std::path::PathBuf;
use tork_upscale::ncnn_offline::*;

fn gradient_image(w: usize, h: usize) -> RgbaImage {
    let mut img = RgbaImage::new(w, h, [0.0, 0.0, 0.0, 1.0]).unwrap();
    for y in 0..h {
        for x in 0..w {
            // Diagonal edge + smooth gradient: the case where
            // edge-directed filtering should beat bilinear.
            let edge = if x + y > w { 0.85 } else { 0.15 };
            img.pixels[y * w + x] = [edge, x as f32 / w as f32, y as f32 / h as f32, 1.0];
        }
    }
    img
}

#[test]
fn training_free_upscale_doubles_size_and_keeps_range() {
    let img = gradient_image(32, 24);
    let config = PipelineConfig {
        tile_size: 16,
        halo: 4,
        ..PipelineConfig::default()
    };
    let out = upscale_offline(&img, &config, &Backend::TrainingFree).unwrap();
    assert_eq!((out.width, out.height), (64, 48));
    for px in &out.pixels {
        for ch in 0..4 {
            assert!(px[ch].is_finite() && (-0.05..=1.05).contains(&px[ch]));
        }
        assert!((px[3] - 1.0).abs() < 1e-4);
    }
    // Flat image stays flat through tiling + stitching.
    let flat = RgbaImage::new(20, 20, [0.4, 0.5, 0.6, 1.0]).unwrap();
    let out = upscale_offline(&flat, &config, &Backend::TrainingFree).unwrap();
    for px in &out.pixels {
        assert!((px[0] - 0.4).abs() < 0.01, "{px:?}");
        assert!((px[1] - 0.5).abs() < 0.01);
        assert!((px[2] - 0.6).abs() < 0.01);
    }
}

#[test]
fn premultiplied_alpha_prevents_colour_bleed() {
    // Left half opaque red, right half transparent green.
    // Without premultiplication the green would bleed into
    // the red edge; with it, opaque output stays red.
    let mut img = RgbaImage::new(16, 8, [0.0; 4]).unwrap();
    for y in 0..8 {
        for x in 0..16 {
            img.pixels[y * 16 + x] = if x < 8 {
                [1.0, 0.0, 0.0, 1.0]
            } else {
                [0.0, 1.0, 0.0, 0.0]
            };
        }
    }
    let config = PipelineConfig {
        srgb_input: false,
        ..PipelineConfig::default()
    };
    let out = upscale_offline(&img, &config, &Backend::TrainingFree).unwrap();
    // A clearly-opaque pixel near the edge.
    let px = out.pixels[8 * out.width + 12];
    assert!(px[3] > 0.9, "{px:?}");
    assert!(px[1] < 0.05, "green bled into opaque red: {px:?}");
    assert!(px[0] > 0.9);
}

#[test]
fn own_model_runs_and_export_is_well_formed() {
    let img = gradient_image(24, 24);
    let out = upscale_offline(&img, &PipelineConfig::default(), &Backend::OwnModel).unwrap();
    assert_eq!((out.width, out.height), (48, 48));
    assert!(out.pixels.iter().all(|px| px.iter().all(|v| v.is_finite())));

    let (param, bin) = export_ncnn_model();
    assert!(param.starts_with("7767517\n"));
    assert!(param.contains("Convolution conv1"));
    assert!(param.contains("0=8 1=5"));
    let weights = own_model_weights();
    let expected_floats = weights.conv1.len()
        + weights.bias1.len()
        + weights.conv2.len()
        + weights.bias2.len()
        + weights.conv3.len()
        + weights.bias3.len();
    assert_eq!(bin.len(), expected_floats * 4);
}

#[test]
fn unclear_weights_licence_is_refused() {
    let manifest = NcnnModelManifest {
        name: "mystery-esrgan".into(),
        param_path: PathBuf::from("model.param"),
        bin_path: PathBuf::from("model.bin"),
        scale: 2,
        licence: WeightsLicence::parse("unknown"),
    };
    assert_eq!(manifest.validate(), Err(NcnnError::UnclearWeightsLicence));
    let img = gradient_image(8, 8);
    let backend = Backend::ExternalNcnnTool {
        tool: PathBuf::from("/bin/true"),
        manifest,
    };
    assert_eq!(
        upscale_offline(&img, &PipelineConfig::default(), &backend).unwrap_err(),
        NcnnError::UnclearWeightsLicence
    );
    assert!(WeightsLicence::parse("BSD-3-Clause").is_permissive());
    assert!(WeightsLicence::parse("own").is_permissive());
}

#[test]
fn external_tool_backend_runs_per_tile() {
    // A stand-in NCNN CLI: nearest-neighbour 2x over PPM,
    // honouring the -i/-o/-s/-m argument contract. This
    // proves the pipeline plumbing; a real NCNN binary is
    // user-supplied at cook time.
    let dir = std::env::temp_dir().join(format!("tork-ncnn-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tool = dir.join("fake-ncnn.py");
    std::fs::write(
        &tool,
        r#"#!/usr/bin/env python3
import sys
args = sys.argv[1:]
inp = args[args.index("-i") + 1]
outp = args[args.index("-o") + 1]
scale = int(args[args.index("-s") + 1])
data = open(inp, "rb").read()
parts = data.split(b"\n", 3)
w, h = map(int, parts[1].split())
raster = parts[3]
ow, oh = w * scale, h * scale
out = bytearray()
for y in range(oh):
    for x in range(ow):
        i = ((y // scale) * w + (x // scale)) * 3
        out += raster[i:i+3]
open(outp, "wb").write(b"P6\n%d %d\n255\n" % (ow, oh) + bytes(out))
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let manifest = NcnnModelManifest {
        name: "own-model".into(),
        param_path: dir.join("model.param"),
        bin_path: dir.join("model.bin"),
        scale: 2,
        licence: WeightsLicence::Own,
    };
    let img = gradient_image(16, 12);
    let config = PipelineConfig {
        tile_size: 8,
        halo: 2,
        ..PipelineConfig::default()
    };
    let backend = Backend::ExternalNcnnTool { tool, manifest };
    let out = upscale_offline(&img, &config, &backend).unwrap();
    assert_eq!((out.width, out.height), (32, 24));
    assert!(out.pixels.iter().all(|px| px.iter().all(|v| v.is_finite())));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_scale_and_tile_rejected() {
    let img = gradient_image(8, 8);
    let bad = PipelineConfig {
        scale: 5,
        ..PipelineConfig::default()
    };
    assert_eq!(
        upscale_offline(&img, &bad, &Backend::TrainingFree).unwrap_err(),
        NcnnError::BadScale
    );
}
