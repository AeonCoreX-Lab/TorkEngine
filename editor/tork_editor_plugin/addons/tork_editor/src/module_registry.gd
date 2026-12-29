@tool
extends RefCounted
## Mirror of the Rust module registry (modules/tork_modules/src/lib.rs,
## MODULES) for the editor panel: name, two-tier classification,
## default, and integration status. Re-synced against the Rust
## table (92 entries: 88 integrated, 3 Godot addons, 1 queued;
## the previous mirror had drifted to 89 and missed FluidSynth
## SoundFont and Terrain Sculpt / Paint).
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

const STATUS_INTEGRATED := "integrated"
const STATUS_GODOT_ADDON := "godot_addon"
const STATUS_QUEUED := "queued"

## Read-only rows the panel shows above the registry so the
## scripting/physics defaults are visible where modules are
## managed. These are NOT written to tork_modules.cfg.
const BUILT_INS: Array = [
	["GDScript", "built into the Godot foundation - always on, alongside daslang"],
	["Jolt physics", "default physics (tork_physics) - not a module tick"],
]

# [name, tier, default_enabled, status] -- registry order.
const MODULES: Array = [
	["meshoptimizer", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Steam Audio", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["ozz-animation", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["NVIDIA Blast", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["NVIDIA Flow", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["LimboAI", TIER_COMPILE_TIME, false, STATUS_GODOT_ADDON],
	["RVO2", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Tracy Profiler", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["GameNetworkingSockets", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["WaveFunctionCollapse", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["FastNoiseLite", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Learned Motion Matching", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Basis Universal", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["LZ4", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["FFT Ocean", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["enkiTS", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Brixelizer", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Radiance Cascades", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["FidelityFX FSR 3.1", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Intel XeSS", TIER_COMPILE_TIME, false, STATUS_QUEUED],
	["SPlisHSPlasH", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["NVIDIA FleX / PBF", TIER_RUNTIME, false, STATUS_INTEGRATED],
	["FFT Ocean Compute", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["XPBD Solver", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Runtime Virtual Texturing / Deformation", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Ink (Inkle)", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Yarn Spinner", TIER_COMPILE_TIME, false, STATUS_GODOT_ADDON],
	["Pure Data (libpd)", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["SoLoud", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["FluidSynth SoundFont", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Terrain3D", TIER_COMPILE_TIME, false, STATUS_GODOT_ADDON],
	["FFI Batch Bridge", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["zstd", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["FlatBuffers Serialisation", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Assimp Import", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Detour TileCache", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Tork Editor Plugin", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["In-Editor Modeling (Manifold-style)", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["PCG Graph", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Cinematic Sequencer", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Camera Rig", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["IK Retargeting", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["PSO Cache / Shader Pre-warming", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Async Texture Streaming", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Material Parameter Collection", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Hi-Z GPU Occlusion Culling", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Contact Shadows / CAS / SSGI", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Unified Input / Haptics", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Hardware Auto-Tier Scalability", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Localization / Accessibility", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Scene Diff / Asset Lock", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Vehicle & Tire Physics Gem", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Rollback Netcode / Replay", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Structural Integrity", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["AI Perception / EQS", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Active Ragdoll", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Quadruped Locomotion", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Living Ecosystem AI", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Foliage Interaction / Fire", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Persistent World / Encounters", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Encrypted VFS / Delta Patch", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Interactive Music", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["GPU Particles / 2D Skeletal", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Anime / NPR Shading", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Parkour / Grapple Traversal", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Procedural City / Traffic", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Cloth / Hair Spring-Bone", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Qinggong Traversal", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Martial Combat Timing", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Social Memory / Bounty", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Flight-Sim Profile", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["VAT / Impostor Crowd", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Vehicle Crash Deformation", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Witness / Wanted AI", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Mega-City Streaming / Buoyancy / Interest", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Tactical Destruction", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Kinesthetic Combat", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Living Ecology / World Evolution", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Base Automation / Creature Systems", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Competitive Netcode", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Replay / Observer / Voice Framing", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["GPU Frame Graph / Pass Wiring", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Session / Save / Replication", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["mimalloc Allocator", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Sandboxed Modding", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Debug Overlay / Gizmos", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["daslang Scripting", TIER_COMPILE_TIME, true, STATUS_INTEGRATED],
	["Quirrel Scripting", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Lua Scripting", TIER_COMPILE_TIME, false, STATUS_INTEGRATED],
	["Tork Module Hub", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["Terrain Sculpt / Paint", TIER_RUNTIME, true, STATUS_INTEGRATED],
	["BufferedVRAM Mirror", TIER_RUNTIME, true, STATUS_INTEGRATED],
]


static func find(module_name: String) -> Dictionary:
	for entry in MODULES:
		if String(entry[0]).to_lower() == module_name.to_lower():
			return {"name": entry[0], "tier": entry[1],
				"default_enabled": entry[2], "status": entry[3]}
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


static func count_by_status(status: String) -> int:
	var n := 0
	for entry in MODULES:
		if entry[3] == status:
			n += 1
	return n


## One-line registry truth for panel headers, e.g.
## "92 modules: 88 integrated, 3 Godot addons, 1 queued".
static func summary_text() -> String:
	return "%d modules: %d integrated, %d Godot addons, %d queued" % [
		MODULES.size(), count_by_status(STATUS_INTEGRATED),
		count_by_status(STATUS_GODOT_ADDON),
		count_by_status(STATUS_QUEUED)]


## Short badge text for a module row, e.g. "default on",
## "default off - never a default" for FleX/XeSS.
static func default_badge(module_name: String) -> String:
	var entry := find(module_name)
	if entry.is_empty():
		return ""
	if bool(entry["default_enabled"]):
		return "default on"
	var suffix := ""
	if String(entry["status"]) == STATUS_GODOT_ADDON:
		suffix = " - Godot addon"
	elif String(entry["status"]) == STATUS_QUEUED:
		suffix = " - queued"
	if module_name in ["NVIDIA FleX / PBF", "Intel XeSS",
			"FluidSynth SoundFont"]:
		return "default off - never a default" + suffix
	return "default off" + suffix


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
