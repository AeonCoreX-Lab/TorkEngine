//! Key management: split/encode/reconstruct + pack end to end.
//! Destination in repo: modules/tork_vfs/tests/key.rs

use tork_vfs::key::*;
use tork_vfs::VfsError;

#[test]
fn export_flow_generate_split_embed_reconstruct_pack() {
    // Export time: random key, split, obfuscation-encode shares.
    let key = generate_key().unwrap();
    let shares = split_key(&key, 4).unwrap();
    let salt = b"export-salt-v1";
    let encoded: Vec<Vec<u8>> = shares.iter().map(|s| encode_share(s, salt)).collect();
    let emitted = emit_rust_shares(&shares, salt);
    assert!(emitted.contains("TORK_VFS_ENCODED_SHARES"));

    // Runtime: decode embedded shares, reconstruct, unpack.
    let refs: Vec<&[u8]> = encoded.iter().map(|e| e.as_slice()).collect();
    let recovered = reconstruct_from_encoded(&refs, salt).unwrap();
    assert_eq!(recovered, key);

    let packed = pack_with_shares(&[("level1.tork", b"level-bytes")], &shares, 42).unwrap();
    assert_eq!(read_with_shares(&packed, &shares, "level1.tork").unwrap(), b"level-bytes");
}

#[test]
fn wrong_share_fails_mac_and_missing_share_errors() {
    let key = [3u8; 32];
    let shares = split_key_with_random(&key, &[[1u8; 32], [2u8; 32]]).unwrap();
    let packed = pack_with_shares(&[("a.txt", b"data")], &shares, 1).unwrap();

    // Corrupted share bytes -> wrong key -> HMAC rejection.
    let mut bad = shares.clone();
    let mut bytes = *bad[0].bytes();
    bytes[5] ^= 0x80;
    bad[0] = KeyShare::new(0, 3, bytes).unwrap();
    assert!(matches!(
        read_with_shares(&packed, &bad, "a.txt"),
        Err(SharePackError::Vfs(VfsError::AuthenticationFailed(_)))
    ));

    // Missing share -> explicit key error, not a wrong key.
    assert!(matches!(
        read_with_shares(&packed, &shares[..2], "a.txt"),
        Err(SharePackError::Key(KeyError::MissingShares { expected: 3, got: 2 }))
    ));
}
