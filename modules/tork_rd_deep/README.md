# tork_rd_deep

RenderingDevice deep-level planning/reference layer for TorkEngine:
GI probe hysteresis/scheduling/Chebyshev visibility, shadow cascade
splits/texel snap/PCSS penumbra/normal bias, GTAO horizon visibility,
multi-bounce AO, ACES + eye adaptation, foliage wind gusts/LOD fade/
translucency, water depth absorption/foam/fresnel.

Zero dependencies, `#![forbid(unsafe_code)]`, unit-tested CPU
reference. GPU shader wiring into the `gpu/` harness and device
proof are follow-up; see `docs/rd-deep-patches.md`.
