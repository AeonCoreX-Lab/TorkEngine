@tool
extends RefCounted
## Mirror of the Rust module registry (modules/tork_modules/src/lib.rs,
## MODULES) for the editor panel: name, two-tier classification, and
## default. Re-synced against the Rust table (89 entries;
## the previous 36-entry mirror had drifted: it missed daslang
## Scripting and every module added after the editor plugin, and
## several tiers had changed on the Rust side).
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
##
## Standing defaults the panel must show honestly:
## - daslang Scripting is compile-time and defaults ON
##   -- the one compile-time exception.
## - GDScript is built into the Godot foundation and stays on
##   alongside daslang; it is not a registry module and has no
##   tick (see BUILT_INS below, shown read-only in the panel).
## - Default physics is Jolt (tork_physics); also not a tick here.
## - NVIDIA FleX / PBF and Intel XeSS are never defaults.

const TIER_RUNTIME := "runtime"
const TIER_COMPILE_TIME := "compile_time"

## Read-only rows the panel shows above the registry so the
## scripting/physics defaults are visible where modules are
## managed. These are NOT written to tork_modules.cfg.
const BUILT_INS: Array = [
	["GDScript", "built into the Godot foundation - always on, alongside daslang"],
	["Jolt physics", "default physics (tork_physics) - not a module tick"],
]

# [name, tier, default_enabled] -- keep in registry order.
const MODULES: Array = [
	["meshoptimizer", TIER_RUNTIME, true],
	["Steam Audio", TIER_COMPILE_TIME, false],
	["ozz-animation", TIER_COMPILE_TIME, false],
	["NVIDIA Blast", TIER_RUNTIME, true],
	["NVIDIA Flow", TIER_COMPILE_TIME, false],
	["LimboAI", TIER_COMPILE_TIME, false],
	["RVO2", TIER_RUNTIME, true],
	["Tracy Profiler", TIER_COMPILE_TIME, false],
	["GameNetworkingSockets", TIER_RUNTIME, true],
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
	["SPlisHSPlasH", TIER_RUNTIME, true],
	["NVIDIA FleX / PBF", TIER_RUNTIME, false],
	["FFT Ocean Compute", TIER_COMPILE_TIME, false],
	["XPBD Solver", TIER_RUNTIME, true],
	["Runtime Virtual Texturing / Deformation", TIER_RUNTIME, true],
	["Ink (Inkle)", TIER_RUNTIME, true],
	["Yarn Spinner", TIER_COMPILE_TIME, false],
	["Pure Data (libpd)", TIER_RUNTIME, true],
	["SoLoud", TIER_RUNTIME, true],
	["Terrain3D", TIER_COMPILE_TIME, false],
	["FFI Batch Bridge", TIER_RUNTIME, true],
	["zstd", TIER_RUNTIME, true],
	["FlatBuffers Serialisation", TIER_RUNTIME, true],
	["Assimp Import", TIER_RUNTIME, true],
	["Detour TileCache", TIER_RUNTIME, true],
	["Tork Editor Plugin", TIER_RUNTIME, true],
	["In-Editor Modeling (Manifold-style)", TIER_RUNTIME, true],
	["PCG Graph", TIER_RUNTIME, true],
	["Cinematic Sequencer", TIER_RUNTIME, true],
	["Camera Rig", TIER_RUNTIME, true],
	["IK Retargeting", TIER_RUNTIME, true],
	["PSO Cache / Shader Pre-warming", TIER_RUNTIME, true],
	["Async Texture Streaming", TIER_RUNTIME, true],
	["Material Parameter Collection", TIER_RUNTIME, true],
	["Hi-Z GPU Occlusion Culling", TIER_RUNTIME, true],
	["Contact Shadows / CAS / SSGI", TIER_RUNTIME, true],
	["Unified Input / Haptics", TIER_RUNTIME, true],
	["Hardware Auto-Tier Scalability", TIER_RUNTIME, true],
	["Localization / Accessibility", TIER_RUNTIME, true],
	["Scene Diff / Asset Lock", TIER_RUNTIME, true],
	["Vehicle & Tire Physics Gem", TIER_RUNTIME, true],
	["Rollback Netcode / Replay", TIER_RUNTIME, true],
	["Structural Integrity", TIER_RUNTIME, true],
	["AI Perception / EQS", TIER_RUNTIME, true],
	["Active Ragdoll", TIER_RUNTIME, true],
	["Quadruped Locomotion", TIER_RUNTIME, true],
	["Living Ecosystem AI", TIER_RUNTIME, true],
	["Foliage Interaction / Fire", TIER_RUNTIME, true],
	["Persistent World / Encounters", TIER_RUNTIME, true],
	["Encrypted VFS / Delta Patch", TIER_RUNTIME, true],
	["Interactive Music", TIER_RUNTIME, true],
	["GPU Particles / 2D Skeletal", TIER_RUNTIME, true],
	["Anime / NPR Shading", TIER_RUNTIME, true],
	["Parkour / Grapple Traversal", TIER_RUNTIME, true],
	["Procedural City / Traffic", TIER_RUNTIME, true],
	["Cloth / Hair Spring-Bone", TIER_RUNTIME, true],
	["Qinggong Traversal", TIER_RUNTIME, true],
	["Martial Combat Timing", TIER_RUNTIME, true],
	["Social Memory / Bounty", TIER_RUNTIME, true],
	["Flight-Sim Profile", TIER_COMPILE_TIME, false],
	["VAT / Impostor Crowd", TIER_RUNTIME, true],
	["Vehicle Crash Deformation", TIER_RUNTIME, true],
	["Witness / Wanted AI", TIER_RUNTIME, true],
	["Mega-City Streaming / Buoyancy / Interest", TIER_RUNTIME, true],
	["Tactical Destruction", TIER_RUNTIME, true],
	["Kinesthetic Combat", TIER_RUNTIME, true],
	["Living Ecology / World Evolution", TIER_RUNTIME, true],
	["Base Automation / Creature Systems", TIER_RUNTIME, true],
	["Competitive Netcode", TIER_RUNTIME, true],
	["Replay / Observer / Voice Framing", TIER_RUNTIME, true],
	["GPU Frame Graph / Pass Wiring", TIER_RUNTIME, true],
	["Session / Save / Replication", TIER_RUNTIME, true],
	["mimalloc Allocator", TIER_COMPILE_TIME, false],
	["Sandboxed Modding", TIER_RUNTIME, true],
	["Debug Overlay / Gizmos", TIER_RUNTIME, true],
	["daslang Scripting", TIER_COMPILE_TIME, true],
	["Quirrel Scripting", TIER_COMPILE_TIME, false],
	["Lua Scripting", TIER_COMPILE_TIME, false],
	["Tork Module Hub", TIER_RUNTIME, true],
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


static func count_by_tier(tier: String) -> int:
	var n := 0
	for entry in MODULES:
		if entry[1] == tier:
			n += 1
	return n


## Short badge text for a module row, e.g. "default on",
## "default off - never a default" for FleX/XeSS.
static func default_badge(module_name: String) -> String:
	var entry := find(module_name)
	if entry.is_empty():
		return ""
	if bool(entry["default_enabled"]):
		return "default on"
	if module_name in ["NVIDIA FleX / PBF", "Intel XeSS"]:
		return "default off - never a default"
	return "default off"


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
