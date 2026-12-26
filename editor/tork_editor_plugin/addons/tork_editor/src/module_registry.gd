@tool
extends RefCounted
## Mirror of the Rust module registry (modules/tork_modules/src/lib.rs,
## MODULES) for the editor panel: name, two-tier classification, and
## default. Copied 2026-12-26.
##
## This is a deliberate, documented duplication: the registry lives in
## Rust and has no generated JSON/GDScript export yet. When MODULES
## changes, update this table in the same change. The panel also
## preserves unknown names found in tork_modules.cfg (and reports
## them) instead of silently dropping them, so drift is visible
## rather than destructive.
##
## Tier rules (docs/module-toggles.md):
## - "runtime": editor tick, no rebuild, saved in tork_modules.cfg.
## - "compile_time": build feature flag; off = not built. The editor
##   shows these locked with "needs rebuild"; changing one is a
##   project build setting, not a live switch.

const TIER_RUNTIME := "runtime"
const TIER_COMPILE_TIME := "compile_time"

# [name, tier, default_enabled] — keep in registry order.
const MODULES: Array = [
	["meshoptimizer", TIER_RUNTIME, true],
	["Steam Audio", TIER_COMPILE_TIME, false],
	["ozz-animation", TIER_COMPILE_TIME, false],
	["NVIDIA Blast", TIER_COMPILE_TIME, false],
	["NVIDIA Flow", TIER_COMPILE_TIME, false],
	["LimboAI", TIER_COMPILE_TIME, false],
	["RVO2", TIER_RUNTIME, true],
	["Tracy Profiler", TIER_COMPILE_TIME, false],
	["GameNetworkingSockets", TIER_COMPILE_TIME, false],
	["WaveFunctionCollapse", TIER_RUNTIME, true],
	["FastNoiseLite", TIER_RUNTIME, true],
	["Learned Motion Matching", TIER_COMPILE_TIME, false],
	["Basis Universal", TIER_COMPILE_TIME, false],
	["LZ4", TIER_RUNTIME, true],
	["FFT Ocean", TIER_RUNTIME, true],
	["enkiTS", TIER_RUNTIME, true],
	["Brixelizer", TIER_COMPILE_TIME, false],
	["Radiance Cascades", TIER_COMPILE_TIME, false],
	["FidelityFX FSR 3.1", TIER_COMPILE_TIME, false],
	["Intel XeSS", TIER_COMPILE_TIME, false],
	["SPlisHSPlasH", TIER_COMPILE_TIME, false],
	["NVIDIA FleX / PBF", TIER_COMPILE_TIME, false],
	["FFT Ocean Compute", TIER_COMPILE_TIME, false],
	["XPBD Solver", TIER_RUNTIME, true],
	["Runtime Virtual Texturing / Deformation", TIER_RUNTIME, true],
	["Ink (Inkle)", TIER_RUNTIME, true],
	["Yarn Spinner", TIER_COMPILE_TIME, false],
	["Pure Data (libpd)", TIER_COMPILE_TIME, false],
	["SoLoud", TIER_COMPILE_TIME, false],
	["Terrain3D", TIER_COMPILE_TIME, false],
	["FFI Batch Bridge", TIER_RUNTIME, true],
	["zstd", TIER_RUNTIME, true],
	["FlatBuffers Serialisation", TIER_RUNTIME, true],
	["Assimp Import", TIER_RUNTIME, true],
	["Detour TileCache", TIER_RUNTIME, true],
	["Tork Editor Plugin", TIER_RUNTIME, true],
]


static func find(module_name: String) -> Dictionary:
	for entry in MODULES:
		if String(entry[0]).to_lower() == module_name.to_lower():
			return {"name": entry[0], "tier": entry[1], "default_enabled": entry[2]}
	return {}


static func defaults() -> Dictionary:
	var out := {}
	for entry in MODULES:
		out[entry[0]] = entry[2]
	return out


## Mirror of feature_name() in modules/tork_modules/src/toggle.rs:
## "Steam Audio" -> "steam-audio", "FidelityFX FSR 3.1" ->
## "fidelityfx-fsr-3-1".
static func feature_name(module_name: String) -> String:
	var out := ""
	for i in module_name.length():
		var c := module_name[i]
		if (c >= "a" and c <= "z") or (c >= "0" and c <= "9"):
			out += c
		elif c >= "A" and c <= "Z":
			out += c.to_lower()
		elif not out.is_empty() and not out.ends_with("-"):
			out += "-"
	return out.trim_suffix("-")
