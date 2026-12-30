# RenderingDevice deep-level patches

Study basis (open-source engines, ideas only, own implementation):

- O3DE Atom DiffuseProbeGrid: probe-volume diffuse GI with view/normal
  bias — https://www.docs.o3de.org/docs/user-guide/components/reference/atom/diffuse-probe-grid/
  Atom feature set (HDR display mapper, post volumes, TAA):
  https://www.docs.o3de.org/docs/atom-guide/features/
- WickedEngine (MIT): cascaded shadow maps, soft PCF, screen-space
  contact shadows, SSAO/HBAO, vegetation particles —
  https://gamefromscratch.com/wickedengine-c-open-source-game-engine/
- Filament: CSM with PCF/DPCF/PCSS, contact shadows, SSAO, HDR tone
  mappers (ACES/AgX/PBR Neutral), refraction —
  https://opendeer.net/en/repo/google/filament
  Shadow options incl. practical splits and normal bias:
  https://thermion.dev/shadows/

## What was added

New modular crate `modules/tork_rd_deep` (one file per system):

- `gi.rs` — probe hysteresis alpha with relative-change detection
  (stable when static, snaps when lighting changes), budgeted
  stale/error-prioritised probe scheduler for mobile amortisation,
  Chebyshev visibility from depth moments for wall leak reduction.
- `shadows.rs` — practical (log/uniform blend) cascade splits,
  texel-snapped cascade origins (no shadow swimming), PCSS penumbra
  radius from blocker distance (sharp contact, soft far), slope-scaled
  normal bias (acne vs peter-panning balance), cascade seam cross-fade.
- `post.rs` — GTAO horizon-arc visibility, multi-bounce AO tint so
  occluded areas keep colour instead of flat black, ACES filmic fit
  with pre-exposure, rate-limited eye adaptation.
- `foliage.rs` — travelling gust fronts + per-tree jitter + flutter,
  height-quadratic bend (trunk planted), alpha-scissor LOD threshold
  fade, wrap-diffuse leaf translucency with backlight term.
- `water.rs` — Beer-Lambert depth absorption (red first), shoreline +
  crest foam with breakup, Schlick fresnel (F0 0.02), detail-normal
  distance fade, underwater blend.

## Honest limits

CPU reference/planning layer, unit tests only. Not yet wired into
the `gpu/` CompositorEffect harness shaders, not real-GPU or phone
proven. Next step: port each module to its harness pass (GI probe
update, shadow cascade uniforms, GTAO compute, foliage bend shader
gust term, water material uniforms) and measure on device.
