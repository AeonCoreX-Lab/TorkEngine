# tork_crash — vehicle crash deformation + crash reporting (Rust)

Own implementation, zero external dependencies. Two separate
concerns share this crate name: gameplay crash damage (below) and
crash reporting (`src/report/`, further down).

Gameplay crash damage in three parts:

- **Vertex deformation** (`src/deform.rs`): an impact (point,
 direction, radius, depth — supplied by the caller's physics
 step) pushes nearby vertices along the impact direction with a
 smooth quadratic falloff, scaled by panel stiffness. Dents
 accumulate permanently across impacts and are hard-clamped to a
 maximum depth per vertex. `repair(fraction)` lerps dents back
 out. The impact report (affected count, max dent, absorbed
 displacement) is a hook for audio/particles.
- **Breakable joints** (`src/joint.rs`): force/torque limits with
 a combined stress ratio. Past the limit the joint breaks
 instantly; sustained load above the yield fraction accumulates
 fatigue damage until failure. Remaining-strength fraction is
 exposed for creak/wobble feedback.
- **Damage zones** (`src/zones.rs`): named spherical zones
 (engine, fuel, cabin, wheels...) with health, linear-falloff
 damage from impact points, Intact/Damaged/Critical/Destroyed
 states, and a health-weighted overall integrity figure.

## Crash reporting (`src/report/`)

Crashpad/Sentry-shaped crash reporting, written from scratch for
TorkEngine — no upstream code, no upstream dependency:

- **Report format** (`model.rs`, `json.rs`): `CrashReport` with
 schema version, report id, timestamp, build info (app name/
 version, build id, channel, engine version, OS, arch), panic
 message + source location, breadcrumbs, thread list, module
 list, session id, tags, and a `user_consent` flag (default
 `false`). Serialised by this crate's own JSON writer (correct
 string escaping; writer only, no parser).
- **Breadcrumbs** (`breadcrumbs.rs`): fixed-capacity ring buffer;
 oldest events are evicted, snapshot is chronological.
- **Panic hook** (`hook.rs`): opt-in `install_panic_hook(config)`
 — nothing is captured until the game calls it, and only once.
 A panic builds a report (global breadcrumbs + consent state
 included), enqueues it on disk, then chains the previous hook.
 `record_breadcrumb` / `set_user_consent` update global state.
- **On-disk queue** (`queue.rs`): one JSON file per report,
 atomic write (temp file + fsync + rename + directory fsync),
 pending list, read, ack (delete after upload), and prune by
 count/bytes so a crash loop cannot fill the disk. Report ids
 that could escape the queue directory are rejected.
- **Tork minidump container** (`report/minidump.rs`): own binary
 crash snapshot (`TORKDMP1` magic, version, timestamp, TLV text
 sections — meta/panic/backtrace/breadcrumbs/threads/modules/
 tags — CRC-32 trailer, unknown sections skipped by the parser,
 full parser + round-trip). The panic hook writes a `.dmp`
 beside the `.json` report in the queue (`write_minidump`,
 default on; queue prune counts dumps too). **NOT a Microsoft
 MDMP minidump** — not readable by WinDbg/`minidump_stackwalk`,
 no registers, no memory regions, no native stack unwinding;
 backtrace is text only, captured in-hook (includes hook
 frames). Panic-only: native crashes still produce no dump.
- **Upload payload** (`upload.rs`): builds the HTTP request
 description only — method, URL, headers, redacted JSON body,
 timeout — plus a retry policy (exponential backoff with
 deterministic jitter, 429/5xx/network retry rules, `Retry-After`
 handling). It sends nothing; the caller owns the HTTP stack.
 Building a payload for a report without user consent is refused.
- **Privacy redaction** (`redact.rs`): scrubs home paths,
 `/home/<user>/`, `/Users/<user>/`, `C:\Users\<user>\`, known
 usernames (whole-word) and email shapes from every free-text
 field before upload. Best-effort string scrubbing, not a
 guarantee — never record secrets in breadcrumbs.
- **Modules** (`model.rs::loaded_modules`): best-effort Linux
 `/proc/self/maps` parsing; empty elsewhere, caller-supplied
 module lists always work. Threads beyond the current one are
 caller-supplied; frame strings are whatever the caller captured.

Typical flow: install the hook at startup with consent `false`,
record breadcrumbs during play, update consent when the user
decides; on next launch, read pending reports from the queue,
build payloads for consented ones, send them with the game's own
HTTP client honouring the retry policy, and ack on success.

### Licence note (verified)

The design shape (structured report, breadcrumbs, queued upload)
is inspired by established crash reporters. For the record:
Crashpad is Apache-2.0 licensed. Sentry's client SDKs are MIT
licensed, but the Sentry server itself is not MIT — it is
source-available under the Functional Source License
(FSL-1.1-Apache-2.0, converting to Apache-2.0 after two years).
No code from either project is copied or depended on here; this
module is TorkEngine's own implementation under the crate's MIT
licence.

## Tests (24, all passing)

Deformation (8): falloff shape (near dents more than far, outside
untouched), permanent accumulation + max clamp, stiffness scaling
+ repair, instant joint failure, fatigue accumulation to failure
and combined force+torque overload, zone falloff/state
transitions, destruction + repair, degenerate-input no-ops.

Reporting (9): JSON escaping + all report sections, breadcrumb
ring eviction, redaction of paths/usernames/emails (whole-word
only), queue atomic enqueue/pending/ack/prune, path-traversal
rejection, consent + endpoint gates on payload building, retry
backoff/status/`Retry-After` rules, panic hook install-once with
a real caught panic landing in the queue, best-effort module list.

Minidump (7): container round-trip (all sections), unknown-section
skip, bad magic/version/CRC/truncation rejection, escaping,
queue `.dmp` write + parse, corruption detection.

## Honest limits

- Cosmetic/gameplay deformation, not crash physics: no material
 model, no crumple-zone energy management, no self-collision, no
 structural load paths. Dent depth is whatever the caller passes;
 converting impact energy to depth is game tuning.
- Vertices move independently — no mesh smoothing, normal
 recomputation, tearing, or detached-part spawning. A dented mesh
 keeps its topology; normals are the renderer's problem.
- Deformation is body-local and one-way: dents do not feed back
 into the collision shape unless the caller rebuilds it.
- Joint fatigue is a linear damage accumulator, not an S-N curve;
 zone falloff is linear in distance, not shaped by armour or
 impact angle.
- No Godot node wrapper yet; the caller maps physics contacts
 (default physics Jolt) to impact calls.
- Reporting catches Rust panics only: no native crash capture
 (segfault/abort/GPU fault/OOM kill), no native minidump capture
 (the `.dmp` is the Tork `TORKDMP1` container only, not MDMP,
 no registers/memory), no stack unwinding, no symbolication,
 no out-of-process handler. A native crash still loses the
 report; that needs a separate handler process design.
- Reporting sends nothing by itself: no HTTP client, no server,
 no grouping/dedup/fingerprinting of reports. Payload + retry
 policy only, consent-gated.
- Thread frames and non-Linux module lists are caller-supplied;
 redaction is best-effort scrubbing, not proof that a report
 contains no personal data.

Queued: normal recomputation helper, detached-part spawn events,
per-vertex stiffness from a paint mask; reporting: Godot-side
breadcrumb/consent wiring, upload worker on next launch.
