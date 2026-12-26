//! Real native codec smoke test. Only compiled with the
//! `basis-ffi` feature, which links Basis Universal built from
//! the pinned source (see README / native-basis workflow).
#![cfg(feature = "basis-ffi")]

use tork_basis::basis_ffi::{
    codec_status, codec_version, encode_rgba8, transcode_level, CodecStatus,
    EncodeRequest,
};
use tork_basis::{GpuFormat, Ktx2File};

#[test]
fn native_codec_encodes_and_transcodes() {
    assert_eq!(codec_status(), CodecStatus::Available);
    let version = codec_version().expect("codec version");
    assert!(version > 0);

    // 64x64 gradient, opaque.
    let (w, h) = (64u32, 64u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            pixels[i] = (x * 4) as u8;
            pixels[i + 1] = (y * 4) as u8;
            pixels[i + 2] = 128;
            pixels[i + 3] = 255;
        }
    }

    for uastc in [false, true] {
        let req = EncodeRequest {
            width: w,
            height: h,
            uastc,
            srgb: true,
            generate_mips: true,
        };
        let ktx2 = encode_rgba8(&pixels, &req).unwrap();
        assert!(ktx2.len() > 100, "encoded file too small: {}", ktx2.len());
        // Our own container layer must parse what the codec wrote.
        let file = Ktx2File::parse(&ktx2).unwrap();
        assert_eq!(file.header.pixel_width, w);
        assert_eq!(file.header.pixel_height, h);

        // Transcode level 0 to RGBA32 and BC7; sizes are exact.
        let rgba = transcode_level(&file, 0, GpuFormat::Rgba32).unwrap();
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        let bc7 = transcode_level(&file, 0, GpuFormat::Bc7).unwrap();
        assert_eq!(bc7.len(), ((w / 4) * (h / 4) * 16) as usize);
        let astc = transcode_level(&file, 0, GpuFormat::Astc4x4).unwrap();
        assert_eq!(astc.len(), bc7.len());
    }
    println!("BASIS_NATIVE_OK version={version} etc1s+uastc encode, rgba32/bc7/astc transcode");
}
