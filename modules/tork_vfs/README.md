# tork_vfs — encrypted VFS + delta patcher (Rust)

Zero-dependency encrypted virtual file system and binary delta
patcher for TorkEngine, with own implementations of ChaCha20,
SHA-256 and HMAC-SHA256.

## How it works

- **ChaCha20** (`chacha20`): RFC 8439 stream cipher — block
  function, keystream XOR, encrypt = decrypt. Verified against
  the RFC 8439 §2.3.2 block test vector.
- **SHA-256** (`sha256`): FIPS 180-4, streaming hasher, verified
  against published vectors including the two-block padding case.
- **HMAC-SHA256** (`hmac`): RFC 2104, verified against RFC 4231
  vectors, with constant-time tag comparison.
- **Pack container** (`pack`): many files in one blob; each file
  is encrypted under its own nonce (seed + index) and
  authenticated encrypt-then-MAC with HMAC over
  (name, nonce, ciphertext). `list` reads the directory without
  the key; `read` verifies the tag before decrypting and fails on
  wrong key or any tampering.
- **Delta patcher** (`delta`): block-match diff — every 16-byte
  window of the old blob is indexed, the new blob is scanned
  greedily extending byte-verified matches into Copy ops, the
  rest becomes Insert ops. Patches serialise to a compact binary
  form; applying reproduces the new blob exactly (insertions,
  deletions, shifts and small edits all round-trip in tests, and
  a 100-byte edit in a 50 KB file patches in under 1 KB).

## Key management (`key`)

Export flow: `generate_key()` (OS CSPRNG via `/dev/urandom` —
Linux/Android/macOS/BSD; on platforms without it, notably
Windows, it returns an error with **no insecure fallback** and
the exporter must supply bytes from the platform CSPRNG, e.g.
BCryptGenRandom) → `split_key(key, n)` (n-of-n XOR shares,
2..=16, every share required) → `encode_share` /
`emit_rust_shares` to embed obfuscated shares in the shipped
binary. Runtime: `reconstruct_from_encoded` (or
`pack_with_shares` / `read_with_shares` /
`unpack_all_with_shares`) rebuilds the key; a missing, duplicate
or mismatched share is an explicit error, and corrupted share
bytes yield a wrong key that the pack HMAC rejects.

**Obfuscation, not secrecy:** splitting + encoding only removes
the single greppable key constant. Anyone with the binary can
run/patch it or read the reconstructed key from memory; this is
not DRM and does not protect assets from a determined attacker.

## Honest limits

**Not audited cryptography.** Algorithms match published test
vectors, but there is no side-channel hardening beyond
constant-time tag comparison and no key derivation. Key
management (above) is obfuscation, not secrecy. The caller must
use a fresh nonce seed (or key) per pack or keystreams
repeat. File names are stored in plaintext, and one key serves
both encryption and HMAC. Treat packs as asset
obfuscation-plus-integrity, not protection for real secrets.
The delta matcher is greedy (not optimal) and indexes every
window, so memory grows with old-blob size.

## Tests

`cargo test --release` — SHA-256 vectors + streaming parity,
HMAC RFC 4231 vectors, ChaCha20 RFC 8439 block vector and
round-trip, pack list/read/unpack, wrong-key and tamper
rejection, delta round-trips (identical, small edit, insertion
shift, deletion, empty), patch encode/decode errors, and key
management (split/reconstruct, share encode/decode, missing /
duplicate / mismatched / corrupted shares, emitted-share
embedding, generate-split-embed-reconstruct-pack end to end).
17 tests, all passing.
