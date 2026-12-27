# Post-quantum cryptography (PQC) — opt-in hybrid suites

Status: **opt-in, off by default.** Nothing in this document
changes the default build. The classical paths — Noise IK
(`Noise_IK_25519_ChaChaPoly_SHA256`) in `tork_net` and the
zero-dependency ChaCha20/HMAC-SHA256 pack format with XOR-split
keys in `tork_vfs` — are unchanged and remain the defaults.

## Why

A quantum computer running Shor's algorithm breaks X25519.
Traffic recorded today could be decrypted later ("harvest now,
decrypt later"). NIST finalised the first post-quantum standards
on 13 August 2024: **FIPS 203 (ML-KEM)**, FIPS 204 (ML-DSA) and
FIPS 205 (SLH-DSA). TorkEngine adopts ML-KEM-768 (NIST security
category 3) in *hybrid* combination with the existing classical
primitives, so security is at least the stronger of the two
against either attacker type — the same approach as Signal's
PQXDH and TLS 1.3's X25519MLKEM768.

## Suites

One registry of suite ids, shared by both modules. Every header
and every key derivation binds the suite id, so keys from
different suites can never be confused.

| Wire | Suite id | Where | Construction |
|---|---|---|---|
| 0x01 | `v1_classical` | default | Noise IK / ChaCha20+HMAC pack (unchanged) |
| 0x02 | `v1_hybrid_x25519_mlkem768` | `tork_net` `pqc` feature | X25519 + ML-KEM-768, HKDF-SHA-384 combiner |
| 0x03 | `v1_mlkem768_xchacha20poly1305` | `tork_vfs` `pqc` feature | ML-KEM-768 encapsulation wrapping the pack key under XChaCha20-Poly1305, HKDF-SHA-384 |

### tork_net hybrid exchange (`modules/tork_net/src/pqc.rs`)

Responder generates a hybrid keypair (X25519 + ML-KEM-768) per
handshake; initiator encapsulates with a fresh ephemeral X25519
key. Both shared secrets (32 B each) are combined as
`HKDF-SHA-384(ikm = x25519_ss ‖ mlkem_ss)`, with the salt binding
the suite id and the full transcript (responder public key +
ciphertext), and per-direction info labels. Output is the same
shape the secure transport already consumes: 32-byte send/recv
ChaCha20-Poly1305 keys + 32-byte handshake hash
(`HybridSessionKeys::into_session_keys`).

SHA-384 (not SHA-256) in the combiner: Grover's algorithm halves
hash preimage strength, so 384-bit keeps ~192-bit post-quantum
preimage resistance, above ML-KEM-768's category-3 target.
Existing SHA-256 uses elsewhere are untouched. BLAKE3 was
considered and deliberately skipped: it would add a dependency
for no security gain over HKDF-SHA-384 here.

ML-KEM provides confidentiality only, **not authentication**.
Peer authentication still comes from the existing identity
layer; the hybrid public key / ciphertext must be bound to the
authenticated handshake (or authenticated out of band), or the
exchange is open to active man-in-the-middle.

### tork_vfs pack-key wrapping (`modules/tork_vfs/src/pqc.rs`)

A pack key can be wrapped for a recipient holding an ML-KEM-768
decapsulation key: encapsulate, derive wrap key + 24-byte nonce
via HKDF-SHA-384, encrypt the 32-byte pack key with
XChaCha20-Poly1305, suite id + ciphertext as associated data.
Header: `magic "TKPQC1" | suite u8 | ct_len u16 | ct |
wrapped_len u16 | wrapped_key` (1147 bytes total). Unknown suite
ids are rejected; a wrong decapsulation key fails AEAD
verification (ML-KEM implicit rejection). This is for
distributing packs to a named recipient — it does not change
the limit in `key.rs`: a shipped binary that can unwrap a key
can be made to reveal it. Not DRM.

## Sizes (FIPS 203 / FIPS 204, verified against the crates)

| Item | Bytes |
|---|---|
| ML-KEM-768 encapsulation (public) key | 1184 |
| ML-KEM-768 ciphertext | 1088 |
| ML-KEM shared secret | 32 |
| ML-KEM decapsulation seed (private) | 64 |
| Hybrid public key on the wire (32 + 1184) | 1216 |
| Hybrid ciphertext on the wire (32 + 1088) | 1120 |
| Wrapped pack-key header (suite 0x03) | 1147 |
| ML-DSA-65 verifying (public) key | 1952 |
| ML-DSA-65 signature | 3309 |

Handshake messages therefore exceed one datagram; they ride
tork_net's existing fragmentation/reassembly, as large reliable
messages already do. Budget ~1.2 KB extra per handshake flight.

## Dependencies and honest limits

- `ml-kem` 0.3.x (RustCrypto), Apache-2.0 OR MIT, `getrandom`
  feature for OS-CSPRNG key generation. **Pre-1.0 and never
  independently audited.** That is exactly why PQC is opt-in and
  hybrid: a flaw in ML-KEM alone does not weaken the classical
  path, and the feature can be dropped without touching defaults.
- `ml-dsa` 0.1.x (RustCrypto), Apache-2.0 OR MIT, same audit
  status. Not yet a dependency of any module — sizes above were
  verified from the crate for planning. Store/package signing
  with ML-DSA belongs to the store/registry side and is **not**
  done here.
- tork_vfs's `pqc` feature additionally pulls `chacha20poly1305`,
  `hkdf`, `sha2` (all Apache-2.0 OR MIT). The default tork_vfs
  build remains zero-dependency; tork_net's `pqc` implies its
  existing `secure` feature.

## Not done yet

- Engine call-site wiring: the negotiated handshake does not yet
  offer/select the hybrid suite by default; `pqc.rs` is a tested
  building block awaiting that integration and a downgrade-
  resistance design (suite choice must be authenticated).
- ML-DSA signing for the asset store / module registry (separate
  repo/surface).
- Hybrid rekeying policy and handshake-rate limits for the
  larger messages (DoS surface grows with message size).
- Independent audit — none exists for the underlying crates;
  treat PQC here as defence-in-depth, not a guarantee.

## Sources

- NIST FIPS 203, *Module-Lattice-Based Key-Encapsulation
  Mechanism Standard*, 13 Aug 2024.
- NIST FIPS 204, *Module-Lattice-Based Digital Signature
  Standard*, 13 Aug 2024.
- RFC 5869 (HKDF), RFC 7748 (X25519), RFC 8439 (ChaCha20-Poly1305).
- Signal PQXDH specification; draft-ietf-tls-ecdhe-mlkem
  (X25519MLKEM768) — hybrid combiner precedent.
