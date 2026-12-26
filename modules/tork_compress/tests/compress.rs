use tork_compress::{
    compress, decompress, ChunkCompressor, ChunkDecompressor, Codec, CompressError, Options,
    Pack, PackBuilder,
};

fn sample_data(len: usize) -> Vec<u8> {
    // Mix of compressible text and pseudo-random bytes (xorshift, seeded).
    let mut out = Vec::with_capacity(len);
    let mut state: u32 = 0x1234_5678;
    while out.len() < len {
        if (out.len() / 4096) % 2 == 0 {
            out.extend_from_slice(b"the quick brown fox jumps over the lazy dog. ");
        } else {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            out.extend_from_slice(&state.to_le_bytes());
        }
    }
    out.truncate(len);
    out
}

#[test]
fn roundtrip_both_codecs_and_levels() {
    for codec in [Codec::Zstd, Codec::Lz4] {
        for options in [
            Options::fast(codec),
            Options::balanced(codec),
            Options::max(codec),
        ] {
            for len in [0usize, 1, 63, 4096, 256 * 1024] {
                let data = sample_data(len);
                let blob = compress(&data, options).unwrap();
                assert_eq!(decompress(&blob).unwrap(), data, "{codec:?} len {len}");
            }
        }
    }
}

#[test]
fn zstd_beats_lz4_ratio_on_text() {
    let data = sample_data(256 * 1024);
    let zstd = compress(&data, Options::balanced(Codec::Zstd)).unwrap();
    let lz4 = compress(&data, Options::balanced(Codec::Lz4)).unwrap();
    assert!(zstd.len() < lz4.len(), "zstd {} vs lz4 {}", zstd.len(), lz4.len());
    assert!(lz4.len() < data.len());
}

#[test]
fn invalid_level_rejected() {
    let data = b"hello";
    assert!(matches!(
        compress(data, Options::new(Codec::Zstd, 0)),
        Err(CompressError::InvalidLevel { .. })
    ));
    assert!(matches!(
        compress(data, Options::new(Codec::Zstd, 23)),
        Err(CompressError::InvalidLevel { .. })
    ));
    assert!(matches!(
        compress(data, Options::new(Codec::Lz4, 13)),
        Err(CompressError::InvalidLevel { .. })
    ));
}

#[test]
fn corrupt_blob_detected() {
    let data = sample_data(8192);
    let mut blob = compress(&data, Options::balanced(Codec::Zstd)).unwrap();
    // Flip a payload byte: either the codec or the CRC must reject it.
    let mid = blob.len() / 2;
    blob[mid] ^= 0xFF;
    assert!(decompress(&blob).is_err());

    // Corrupt the stored CRC directly: guaranteed CRC mismatch path
    // (payload still decodes to the original bytes).
    let mut blob = compress(&data, Options::balanced(Codec::Lz4)).unwrap();
    blob[14] ^= 0xFF;
    assert!(matches!(
        decompress(&blob),
        Err(CompressError::CrcMismatch { .. })
    ));

    // Bad magic and truncation are distinct errors.
    let mut blob = compress(&data, Options::default()).unwrap();
    blob[0] = b'X';
    assert_eq!(decompress(&blob), Err(CompressError::BadMagic));
    assert_eq!(decompress(&blob[..10]), Err(CompressError::Truncated));
}

#[test]
fn streaming_roundtrip_odd_splits() {
    for codec in [Codec::Zstd, Codec::Lz4] {
        let data = sample_data(200 * 1024);
        let mut compressor =
            ChunkCompressor::with_chunk_size(Options::balanced(codec), 16 * 1024);
        let mut framed = Vec::new();
        // Feed in awkward 7-byte slices.
        for slice in data.chunks(7) {
            framed.extend(compressor.push(slice).unwrap());
        }
        framed.extend(compressor.finish().unwrap());
        assert!(framed.len() < data.len());

        let mut decoder = ChunkDecompressor::new();
        let mut restored = Vec::new();
        // Decode in awkward 13-byte slices.
        for slice in framed.chunks(13) {
            restored.extend(decoder.push(slice).unwrap());
        }
        decoder.finish().unwrap();
        assert_eq!(restored, data, "{codec:?}");
    }
}

#[test]
fn streaming_truncated_and_corrupt_frame() {
    let data = sample_data(64 * 1024);
    let mut compressor = ChunkCompressor::with_chunk_size(Options::default(), 8192);
    let mut framed = compressor.push(&data).unwrap();
    framed.extend(compressor.finish().unwrap());

    // Truncated stream: finish() must complain.
    let mut decoder = ChunkDecompressor::new();
    decoder.push(&framed[..framed.len() - 3]).unwrap();
    assert_eq!(decoder.finish(), Err(CompressError::Truncated));

    // Corrupt one frame's payload: push must error, not emit wrong bytes
    // for that frame.
    let mut corrupt = framed.clone();
    corrupt[100] ^= 0xFF;
    let mut decoder = ChunkDecompressor::new();
    assert!(decoder.push(&corrupt).is_err());
}

#[test]
fn save_pack_roundtrip() {
    let state = sample_data(50 * 1024);
    let mut builder = PackBuilder::new();
    builder
        .add("saves/slot1/state.bin", &state, Options::balanced(Codec::Zstd))
        .unwrap();
    builder
        .add("saves/slot1/meta.json", br#"{"level":3}"#, Options::fast(Codec::Lz4))
        .unwrap();
    builder.add("empty.txt", b"", Options::default()).unwrap();
    let bytes = builder.build().unwrap();

    let pack = Pack::parse(bytes).unwrap();
    assert_eq!(pack.entries().len(), 3);
    assert!(pack.contains("saves/slot1/state.bin"));
    assert_eq!(pack.get("saves/slot1/state.bin").unwrap(), state);
    assert_eq!(pack.get("saves/slot1/meta.json").unwrap(), br#"{"level":3}"#);
    assert_eq!(pack.get("empty.txt").unwrap(), b"");
    pack.verify().unwrap();
    assert!(matches!(
        pack.get("nope"),
        Err(CompressError::EntryNotFound(_))
    ));
    let info = pack
        .entries()
        .into_iter()
        .find(|e| e.name == "saves/slot1/state.bin")
        .unwrap()
        .clone();
    assert_eq!(info.original_len, state.len() as u64);
    assert!(info.stored_len < info.original_len);
}

#[test]
fn save_pack_rejects_bad_names_and_duplicates() {
    let mut builder = PackBuilder::new();
    for bad in ["", "/abs/path", "../escape", "a/../b", "a//b", "a\\b"] {
        assert!(
            matches!(
                builder.add(bad, b"x", Options::default()),
                Err(CompressError::InvalidEntryName(_))
            ),
            "name {bad:?}"
        );
    }
    builder.add("ok.bin", b"x", Options::default()).unwrap();
    assert!(matches!(
        builder.add("ok.bin", b"y", Options::default()),
        Err(CompressError::DuplicateEntry(_))
    ));
}

#[test]
fn save_pack_corruption_detected() {
    let mut builder = PackBuilder::new();
    builder
        .add("state.bin", &sample_data(8192), Options::balanced(Codec::Zstd))
        .unwrap();
    let bytes = builder.build().unwrap();

    // Flip a payload byte: trailer CRC catches it at parse time.
    let mut corrupt = bytes.clone();
    let mid = corrupt.len() / 2;
    corrupt[mid] ^= 0xFF;
    assert!(matches!(
        Pack::parse(corrupt),
        Err(CompressError::CrcMismatch { .. })
    ));

    // Truncation and bad magic.
    assert!(Pack::parse(bytes[..bytes.len() - 10].to_vec()).is_err());
    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    // Fix the trailer so the magic check is what fires.
    let body_end = bad_magic.len() - 4;
    let trailer = tork_compress::crc32(&bad_magic[..body_end]);
    bad_magic[body_end..].copy_from_slice(&trailer.to_le_bytes());
    assert_eq!(Pack::parse(bad_magic).err(), Some(CompressError::BadMagic));
}

#[test]
fn crc32_known_vector() {
    // Standard CRC-32 check value for "123456789".
    assert_eq!(tork_compress::crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(tork_compress::crc32(b""), 0);
}
