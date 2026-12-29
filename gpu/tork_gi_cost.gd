extends RefCounted
## Measured GI cost collector: RenderingDevice timestamp
## samples around the harness GI segment -> robust summaries
## -> the `tork_gi_cost` JSON document the Rust calibration
## layer (`tork_gpu::gi_cost`) and the editor Render dock read.
##
## Methodology (docs/gi-measured-cost.md): GPU timestamp deltas
## bracket the GI passes only, the first samples after a mode
## switch are warmup (pipeline compile, cache fill) and are
## discarded + counted, summaries are median/p95 rather than a
## bare mean, and provenance is derived from the adapter name
## so lavapipe CI numbers can never be mistaken for a real
## GPU. This file measures nothing by itself; the harness owns
## the dispatch and the timestamp markers.

const GI_PASS_NAMES := {
	"gi_update": true,
	"gi_voxelise": true,
	"gi_probe_classify": true,
	"gi_cascade": true,
	"gi_cascade_sample": true,
	"gi_brixel_inject": true,
	"gi_brixel_cache_update": true,
	"gi_brixel_probe_spawn": true,
	"gi_brixel_probe_fill": true,
	"gi_brixel_probe_project": true,
	"gi_brixel_irradiance_update": true,
	"gi_brixel_resolve": true,
	"ssgi_raymarch": true,
	"ssgi_denoise": true,
}

const MODE_NAMES: Array[String] = [
	"screen_space", "cascade", "brixel", "ssgi",
	"cascade_ssgi", "brixel_ssgi",
]

var warmup_per_mode: int = 3
var max_samples_per_mode: int = 600

var _samples: Dictionary = {} # mode -> Array of [gpu_ms, cpu_ms]
var _last_mode: String = ""
var _warmup_remaining: int = 0
var warmup_discarded: int = 0
var rejected_samples: int = 0


static func is_gi_pass(pass_name: String) -> bool:
	return GI_PASS_NAMES.has(pass_name)


## Mode name for the harness toggles, mirroring
## `tork_gpu::GiMode::name`. Brixel takes precedence over
## cascade (one world tier per frame, as the harness runs).
static func mode_name(gi_enabled: bool, cascade: bool,
		brixel: bool, ssgi: bool) -> String:
	if not gi_enabled:
		return "off"
	if brixel:
		return "brixel_ssgi" if ssgi else "brixel"
	if cascade:
		return "cascade_ssgi" if ssgi else "cascade"
	return "ssgi" if ssgi else "screen_space"


## Provenance from the adapter name: software Vulkan is
## labelled as what it is, everything else is a real device.
## Callers may override when they know better (CPU reference).
static func provenance_for_adapter(adapter: String) -> String:
	var lower := adapter.to_lower()
	if lower.contains("llvmpipe") or lower.contains("lavapipe") \
			or lower.contains("swiftshader"):
		return "lavapipe_ci"
	return "real_gpu"


## Extract the GI segment delta from one frame's captured
## timestamps. GPU times are nanoseconds and CPU times
## microseconds in RenderingDevice (engine convention).
## Returns {} when the markers are absent or inconsistent.
static func parse_timestamps(names: Array, gpu_times: Array,
		cpu_times: Array) -> Dictionary:
	var begin := -1
	var end := -1
	for i in names.size():
		if names[i] == "tork_gi_begin":
			begin = i
		elif names[i] == "tork_gi_end":
			end = i
	if begin < 0 or end < 0 or end <= begin:
		return {}
	var gpu_delta := int(gpu_times[end]) - int(gpu_times[begin])
	var cpu_delta := int(cpu_times[end]) - int(cpu_times[begin])
	if gpu_delta < 0:
		return {}
	return {
		"gpu_ms": float(gpu_delta) / 1000000.0,
		"cpu_ms": float(maxi(cpu_delta, 0)) / 1000.0,
	}


func reset() -> void:
	_samples.clear()
	_last_mode = ""
	_warmup_remaining = 0
	warmup_discarded = 0
	rejected_samples = 0


## Record one GI-segment sample. Mode switches restart the
## warmup discard; invalid values are rejected and counted,
## never averaged in.
func record(mode: String, gpu_ms: float, cpu_ms: float) -> void:
	if mode != _last_mode:
		_last_mode = mode
		_warmup_remaining = warmup_per_mode
	if not is_finite(gpu_ms) or gpu_ms < 0.0:
		rejected_samples += 1
		return
	if _warmup_remaining > 0:
		_warmup_remaining -= 1
		warmup_discarded += 1
		return
	if not _samples.has(mode):
		_samples[mode] = []
	var list: Array = _samples[mode]
	list.append([gpu_ms, cpu_ms])
	while list.size() > max_samples_per_mode:
		list.pop_front()


func sample_count(mode: String) -> int:
	return (_samples.get(mode, []) as Array).size()


## Median/p95/min/max/mean/stddev summary for one mode, or {}
## when it has no samples. Same definitions as the Rust
## summariser (nearest-rank p95).
func summary(mode: String) -> Dictionary:
	var list: Array = _samples.get(mode, [])
	if list.is_empty():
		return {}
	var gpu: Array[float] = []
	var cpu: Array[float] = []
	for pair in list:
		gpu.append(float(pair[0]))
		if float(pair[1]) >= 0.0:
			cpu.append(float(pair[1]))
	gpu.sort()
	cpu.sort()
	var mean := 0.0
	for value in gpu:
		mean += value
	mean /= float(gpu.size())
	var variance := 0.0
	for value in gpu:
		variance += (value - mean) * (value - mean)
	variance /= float(gpu.size())
	var p95_index := clampi(int(ceil(0.95 * float(gpu.size()))),
			1, gpu.size()) - 1
	return {
		"samples": gpu.size(),
		"median_ms": _median(gpu),
		"p95_ms": gpu[p95_index],
		"min_ms": gpu[0],
		"max_ms": gpu[gpu.size() - 1],
		"mean_ms": mean,
		"stddev_ms": sqrt(variance),
		"cpu_median_ms": _median(cpu) if not cpu.is_empty() else null,
	}


static func _median(sorted_values: Array[float]) -> float:
	var n := sorted_values.size()
	if n % 2 == 1:
		return sorted_values[n / 2]
	return (sorted_values[n / 2 - 1] + sorted_values[n / 2]) * 0.5


## The full measurement document. `adapter` is the device
## name as reported by RenderingServer; provenance defaults
## to the adapter-derived label.
func report(adapter: String, internal_size: Vector2i,
		allocated_bricks: int, triangle_count: int,
		provenance: String = "") -> Dictionary:
	var modes := {}
	for mode in MODE_NAMES:
		var mode_summary := summary(mode)
		if not mode_summary.is_empty():
			modes[mode] = mode_summary
	return {
		"kind": "tork_gi_cost",
		"version": 1,
		"provenance": provenance if not provenance.is_empty()
			else provenance_for_adapter(adapter),
		"adapter": adapter,
		"width": internal_size.x,
		"height": internal_size.y,
		"allocated_bricks": allocated_bricks,
		"triangle_count": triangle_count,
		"warmup_discarded": warmup_discarded,
		"rejected_samples": rejected_samples,
		"modes": modes,
	}


func to_json(adapter: String, internal_size: Vector2i,
		allocated_bricks: int, triangle_count: int,
		provenance: String = "") -> String:
	return JSON.stringify(report(adapter, internal_size,
			allocated_bricks, triangle_count, provenance))
