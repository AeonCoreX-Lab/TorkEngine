use tork_vfs::*;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        hex(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    // 56-byte FIPS example (exercises two-block padding).
    assert_eq!(
        hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    // Streaming in odd chunks matches one-shot.
    let data: Vec<u8> = (0..10_000u32).map(|i| (i * 31 % 251) as u8).collect();
    let mut h = Sha256::new();
    for chunk in data.chunks(37) {
        h.update(chunk);
    }
    assert_eq!(h.finalize(), sha256(&data));
}

#[test]
fn hmac_rfc4231_vectors() {
    assert_eq!(
        hex(&hmac_sha256(&[0x0b; 20], &[b"Hi There"])),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(
        hex(&hmac_sha256(b"Jefe", &[b"what do ya want for nothing?"])),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    // Multi-part equals concatenated.
    assert_eq!(
        hmac_sha256(b"key", &[b"ab", b"cd"]),
        hmac_sha256(b"key", &[b"abcd"])
    );
}

#[test]
fn chacha20_rfc8439_block_vector() {
    // RFC 8439 §2.3.2 block function test vector.
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = i as u8;
    }
    let nonce: [u8; 12] = [0, 0, 0, 9, 0, 0, 0, 0x4a, 0, 0, 0, 0];
    let block = chacha20::block(&key, &nonce, 1);
    assert_eq!(
        hex(&block),
        "10f1e7e4d13b5915500fdd1fa32071c4c7d1f4c733c068030422aa9ac3d46c4e\
         d2826446079faa0914c2d705d98b02a2b5129cd1de164eb9cbd083e8a2503c4e"
            .replace(char::is_whitespace, "")
    );
}

#[test]
fn chacha20_encrypt_decrypt_round_trip() {
    let key = [7u8; 32];
    let nonce = [3u8; 12];
    let plain: Vec<u8> = (0..5000u32).map(|i| (i % 256) as u8).collect();
    let cipher = chacha20::encrypt(&key, &nonce, &plain);
    assert_ne!(cipher, plain);
    assert_eq!(chacha20::decrypt(&key, &nonce, &cipher), plain);
    // Different nonce -> different keystream.
    assert_ne!(chacha20::encrypt(&key, &[4u8; 12], &plain), cipher);
}

#[test]
fn pack_round_trip_list_and_read() {
    let key = [42u8; 32];
    let files: Vec<(&str, &[u8])> = vec![
        ("textures/hero.png", b"fake-png-bytes"),
        ("audio/theme.ogg", &[1u8; 1000]),
        ("empty.txt", b""),
    ];
    let packed = pack(&files, &key, 12345);
    assert_eq!(list(&packed).unwrap(), vec!["textures/hero.png", "audio/theme.ogg", "empty.txt"]);
    assert_eq!(read(&packed, &key, "textures/hero.png").unwrap(), b"fake-png-bytes");
    assert_eq!(read(&packed, &key, "empty.txt").unwrap(), b"");
    let all = unpack_all(&packed, &key).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[1].1, vec![1u8; 1000]);
    // Plaintext does not appear in the pack.
    assert!(!packed.windows(8).any(|w| w == b"fake-png"));
    assert!(matches!(read(&packed, &key, "nope"), Err(VfsError::NotFound(_))));
}

#[test]
fn pack_rejects_wrong_key_and_tampering() {
    let key = [1u8; 32];
    let packed = pack(&[("a.txt", b"secret data here")], &key, 9);
    assert!(matches!(
        read(&packed, &[2u8; 32], "a.txt"),
        Err(VfsError::AuthenticationFailed(_))
    ));
    let mut tampered = packed.clone();
    let last = tampered.len() - 40; // inside ciphertext, before tag
    tampered[last] ^= 0xff;
    assert!(matches!(
        read(&tampered, &key, "a.txt"),
        Err(VfsError::AuthenticationFailed(_))
    ));
    assert!(matches!(list(b"not a pack"), Err(VfsError::BadMagic)));
    assert!(matches!(list(&packed[..14]), Err(VfsError::Truncated)));
}

fn sample_data(n: usize, seed: u64) -> Vec<u8> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 32) as u8
        })
        .collect()
}

#[test]
fn delta_round_trip_various_edits() {
    let old = sample_data(50_000, 0x1234_5678);
    // Identical.
    let p = diff(&old, &old);
    assert_eq!(apply_patch(&old, &p).unwrap(), old);
    assert!(encode_patch(&p).len() < 200, "identical files patch tiny");
    // Small edit in the middle: patch much smaller than the file.
    let mut new = old.clone();
    new[25_000..25_100].copy_from_slice(&sample_data(100, 99));
    let p = diff(&old, &new);
    assert_eq!(apply_patch(&old, &p).unwrap(), new);
    assert!(encode_patch(&p).len() < 1000, "small edit, small patch: {}", encode_patch(&p).len());
    // Insertion at the front (shifts everything).
    let mut shifted = sample_data(500, 7);
    shifted.extend_from_slice(&old);
    let p = diff(&old, &shifted);
    assert_eq!(apply_patch(&old, &p).unwrap(), shifted);
    // Deletion + append.
    let mut shrunk = old[10_000..].to_vec();
    shrunk.extend_from_slice(b"tail");
    let p = diff(&old, &shrunk);
    assert_eq!(apply_patch(&old, &p).unwrap(), shrunk);
    // Empty old / empty new.
    assert_eq!(apply_patch(b"", &diff(b"", b"hello")).unwrap(), b"hello");
    assert_eq!(apply_patch(b"hello", &diff(b"hello", b"")).unwrap(), b"");
}

#[test]
fn delta_encode_decode_and_errors() {
    let old = sample_data(5000, 5);
    let mut new = old.clone();
    new[100] ^= 0xff;
    let patch = diff(&old, &new);
    let decoded = decode_patch(&encode_patch(&patch)).unwrap();
    assert_eq!(apply_patch(&old, &decoded).unwrap(), new);
    assert!(matches!(decode_patch(b"junk"), Err(DeltaError::BadMagic)));
    assert!(matches!(
        apply_patch(b"wrong length", &patch),
        Err(DeltaError::OldLengthMismatch)
    ));
}
