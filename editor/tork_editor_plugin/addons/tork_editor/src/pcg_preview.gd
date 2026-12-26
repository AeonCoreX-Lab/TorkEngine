@tool
extends RefCounted
## Editor-side PCG run preview: a small deterministic GDScript
## evaluator over the pcg_graph_model document, so the canvas can
## show per-node results (field size / height range / mask
## fraction, point counts / bounds) and plot the final points
## without leaving the editor.
##
## Honest scope: this mirrors the tork_pcg node semantics
## (modules/tork_pcg/src/nodes.rs: same node set, arity, mask
## rejection, height/slope attributes) but it is NOT the Rust
## evaluator and is not bit-identical to it -- noise and RNG
## differ, so exact heights/positions will differ from a Rust
## run. Counts, shapes and ranges are representative; the Rust
## graph remains the source of truth for shipped output. Preview
## caps (grid 256x256, 20000 scatter points) keep a dock click
## from stalling the editor; capped nodes say so in their summary.

const MAX_GRID := 256
const MAX_POINTS := 20000


## Evaluate a pcg_graph_model. Returns
## {ok, errors, order, summaries: {id: String},
##  points: Array[Vector2] (final Points sink, XZ),
##  point_count, bounds: Rect2, capped: bool}.
static func evaluate(model: RefCounted) -> Dictionary:
	var validation: Dictionary = model.validate()
	if not validation["ok"]:
		return {"ok": false, "errors": validation["errors"],
			"order": [], "summaries": {}, "points": [],
			"point_count": 0, "bounds": Rect2(), "capped": false}
	var values := {}
	var summaries := {}
	var capped := false
	var final_points: Array = []
	for id in validation["order"]:
		var node: Dictionary = model.node_by_id(int(id))
		var inputs: Array = []
		for up in node["inputs"]:
			inputs.append(values[int(up)])
		var result := _evaluate_node(str(node["kind"]),
			node["params"], inputs)
		values[int(id)] = result["value"]
		summaries[int(id)] = result["summary"]
		capped = capped or bool(result["capped"])
		if result["value"].get("type", "") == "Points":
			final_points = result["value"]["points"]
	var plot: Array = []
	var bounds := Rect2()
	for i in final_points.size():
		var p: Vector3 = final_points[i]["pos"]
		plot.append(Vector2(p.x, p.z))
		bounds = Rect2(p.x, p.z, 0, 0) if i == 0 \
			else bounds.expand(Vector2(p.x, p.z))
	return {"ok": true, "errors": [], "order": validation["order"],
		"summaries": summaries, "points": plot,
		"point_count": final_points.size(), "bounds": bounds,
		"capped": capped}


static func _evaluate_node(kind: String, params: Dictionary,
		inputs: Array) -> Dictionary:
	match kind:
		"NoiseField":
			return _noise_field(params)
		"MaskThreshold":
			return _mask_threshold(params, inputs[0])
		"Scatter":
			return _scatter(params,
				inputs[0] if not inputs.is_empty() else {})
		"SplinePath":
			return _spline_path(params)
		"Filter":
			return _filter(params, inputs[0],
				inputs[1] if inputs.size() > 1 else {})
		"Jitter":
			return _jitter(params, inputs[0])
		"Merge":
			var merged: Array = []
			for input in inputs:
				merged.append_array(input["points"])
			return _points_result(merged, "Merge: %d point(s)" % merged.size())
	return {"value": {"type": "Points", "points": []},
		"summary": "unknown kind", "capped": false}


static func _points_result(points: Array, summary: String,
		capped: bool = false) -> Dictionary:
	return {"value": {"type": "Points", "points": points},
		"summary": summary, "capped": capped}


static func _field_result(field: Dictionary, summary: String,
		capped: bool = false) -> Dictionary:
	return {"value": field, "summary": summary, "capped": capped}


# --- Field helpers (bilinear height, gradient slope, mask) ---

static func _sample_height(field: Dictionary, x: float, z: float) -> float:
	var w := int(field["width"])
	var d := int(field["depth"])
	if w == 0 or d == 0:
		return 0.0
	var cell := maxf(float(field["cell"]), 0.000001)
	var origin: Array = field["origin"]
	var gx := clampf((x - float(origin[0])) / cell, 0.0, float(w - 1))
	var gz := clampf((z - float(origin[1])) / cell, 0.0, float(d - 1))
	var x0 := int(floor(gx))
	var z0 := int(floor(gz))
	var x1 := mini(x0 + 1, w - 1)
	var z1 := mini(z0 + 1, d - 1)
	var heights: Array = field["heights"]
	var top := lerpf(float(heights[z0 * w + x0]),
		float(heights[z0 * w + x1]), gx - x0)
	var bottom := lerpf(float(heights[z1 * w + x0]),
		float(heights[z1 * w + x1]), gx - x0)
	return lerpf(top, bottom, gz - z0)


static func _sample_slope_deg(field: Dictionary, x: float, z: float) -> float:
	var e := maxf(float(field["cell"]), 0.000001)
	var dx := (_sample_height(field, x + e, z)
		- _sample_height(field, x - e, z)) / (2.0 * e)
	var dz := (_sample_height(field, x, z + e)
		- _sample_height(field, x, z - e)) / (2.0 * e)
	return rad_to_deg(atan(sqrt(dx * dx + dz * dz)))


static func _sample_mask(field: Dictionary, x: float, z: float) -> bool:
	var mask: Array = field.get("mask", [])
	if mask.is_empty():
		return true
	var w := int(field["width"])
	var d := int(field["depth"])
	var cell := maxf(float(field["cell"]), 0.000001)
	var origin: Array = field["origin"]
	var cx := clampi(int(round((x - float(origin[0])) / cell)), 0, w - 1)
	var cz := clampi(int(round((z - float(origin[1])) / cell)), 0, d - 1)
	return bool(mask[cz * w + cx])


static func _make_point(field: Dictionary, x: float, z: float,
		yaw: float = 0.0, scale: float = 1.0) -> Dictionary:
	var height := 0.0
	var slope := 0.0
	if not field.is_empty():
		height = _sample_height(field, x, z)
		slope = _sample_slope_deg(field, x, z)
	return {"pos": Vector3(x, height, z), "yaw": yaw,
		"scale": scale, "height": height, "slope": slope}


# --- Nodes ---

static func _hash01(ix: int, iz: int, seed_value: int) -> float:
	var n := sin(float(ix) * 127.1 + float(iz) * 311.7
		+ float(seed_value) * 74.7) * 43758.5453
	return n - floor(n)


static func _value_noise(x: float, z: float, seed_value: int) -> float:
	var ix := int(floor(x))
	var iz := int(floor(z))
	var fx := x - ix
	var fz := z - iz
	var ux := fx * fx * (3.0 - 2.0 * fx)
	var uz := fz * fz * (3.0 - 2.0 * fz)
	return lerpf(
		lerpf(_hash01(ix, iz, seed_value),
			_hash01(ix + 1, iz, seed_value), ux),
		lerpf(_hash01(ix, iz + 1, seed_value),
			_hash01(ix + 1, iz + 1, seed_value), ux), uz) * 2.0 - 1.0


static func _noise_field(params: Dictionary) -> Dictionary:
	var w := clampi(int(params.get("width", 64)), 1, MAX_GRID)
	var d := clampi(int(params.get("depth", 64)), 1, MAX_GRID)
	var capped := w != int(params.get("width", 64)) \
		or d != int(params.get("depth", 64))
	var cell := maxf(float(params.get("cell", 1.0)), 0.000001)
	var origin: Array = params.get("origin", [0.0, 0.0])
	var feature := maxf(float(params.get("feature_size", 24.0)), 0.000001)
	var amplitude := float(params.get("amplitude", 8.0))
	var base := float(params.get("base_height", 0.0))
	var octaves := clampi(int(params.get("octaves", 4)), 1, 8)
	var seed_value := int(params.get("seed", 1))
	var heights: Array = []
	heights.resize(w * d)
	var lo := INF
	var hi := -INF
	for cz in d:
		for cx in w:
			var wx := float(origin[0]) + cx * cell
			var wz := float(origin[1]) + cz * cell
			var sum := 0.0
			var amp := 1.0
			var freq := 1.0 / feature
			var norm := 0.0
			for _octave in octaves:
				sum += amp * _value_noise(wx * freq, wz * freq, seed_value)
				norm += amp
				amp *= 0.5
				freq *= 2.0
			var h := base + amplitude * sum / maxf(norm, 0.000001)
			heights[cz * w + cx] = h
			lo = minf(lo, h)
			hi = maxf(hi, h)
	var field := {"type": "Field", "width": w, "depth": d,
		"cell": cell, "origin": [float(origin[0]), float(origin[1])],
		"heights": heights, "mask": []}
	return _field_result(field,
		"Field %dx%d, height %.2f..%.2f%s" % [w, d, lo, hi,
			" (preview-capped)" if capped else ""], capped)


static func _mask_threshold(params: Dictionary,
		field: Dictionary) -> Dictionary:
	var threshold := float(params.get("threshold", 2.0))
	var keep_above := bool(params.get("keep_above", true))
	var mask: Array = []
	mask.resize(field["heights"].size())
	var kept := 0
	for i in field["heights"].size():
		var inside := float(field["heights"][i]) >= threshold \
			if keep_above else float(field["heights"][i]) <= threshold
		mask[i] = inside
		kept += 1 if inside else 0
	var out := field.duplicate()
	out["mask"] = mask
	var fraction := float(kept) / maxf(float(mask.size()), 1.0)
	return _field_result(out, "Mask keeps %.1f%% of cells" % (fraction * 100.0))


static func _scatter(params: Dictionary, field: Dictionary) -> Dictionary:
	var rng := RandomNumberGenerator.new()
	rng.seed = int(params.get("seed", 1))
	var wanted := int(params.get("count", 200))
	var count := clampi(wanted, 0, MAX_POINTS)
	var capped := count != wanted
	var area: Dictionary = params.get("area",
		{"min": [-32.0, -32.0], "max": [32.0, 32.0]})
	var lo: Array = area.get("min", [-32.0, -32.0])
	var hi: Array = area.get("max", [32.0, 32.0])
	var min_distance := float(params.get("min_distance", 0.0))
	var points: Array = []
	var attempts := 0
	var max_attempts := maxi(count * 40, 100)
	while points.size() < count and attempts < max_attempts:
		attempts += 1
		var x := rng.randf_range(float(lo[0]), float(hi[0]))
		var z := rng.randf_range(float(lo[1]), float(hi[1]))
		if not field.is_empty() and not _sample_mask(field, x, z):
			continue
		if min_distance > 0.0:
			var too_close := false
			for other in points:
				var p: Vector3 = other["pos"]
				if Vector2(p.x - x, p.z - z).length() < min_distance:
					too_close = true
					break
			if too_close:
				continue
		points.append(_make_point(field, x, z,
			rng.randf_range(0.0, TAU)))
	return _points_result(points,
		"Scatter: %d/%d point(s)%s" % [points.size(), wanted,
			" (preview-capped)" if capped else ""], capped)


static func _spline_path(params: Dictionary) -> Dictionary:
	var raw: Array = params.get("control_points", [])
	var control: Array = []
	for entry in raw:
		if typeof(entry) == TYPE_ARRAY and entry.size() >= 3:
			control.append(Vector3(float(entry[0]),
				float(entry[1]), float(entry[2])))
	if control.size() < 2:
		return _points_result([], "SplinePath: needs 2+ control points")
	var spacing := maxf(float(params.get("spacing", 2.0)), 0.000001)
	# Dense Catmull-Rom polyline, then arc-length resample --
	# the same approach (and approximation) as the Rust node.
	var dense: Array = []
	var segments := control.size() - 1
	for seg in segments:
		var p0: Vector3 = control[maxi(seg - 1, 0)]
		var p1: Vector3 = control[seg]
		var p2: Vector3 = control[seg + 1]
		var p3: Vector3 = control[mini(seg + 2, control.size() - 1)]
		for step in 32:
			var t := float(step) / 32.0
			dense.append(0.5 * ((2.0 * p1)
				+ (-p0 + p2) * t
				+ (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
				+ (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t))
	dense.append(control[control.size() - 1])
	var points: Array = []
	var travelled := 0.0
	var next_at := 0.0
	for i in range(1, dense.size()):
		var a: Vector3 = dense[i - 1]
		var b: Vector3 = dense[i]
		var length := a.distance_to(b)
		while next_at <= travelled + length and points.size() < MAX_POINTS:
			var u := (next_at - travelled) / maxf(length, 0.000001)
			var pos := a.lerp(b, clampf(u, 0.0, 1.0))
			var dir := b - a
			points.append({"pos": pos,
				"yaw": atan2(dir.x, dir.z), "scale": 1.0,
				"height": pos.y, "slope": 0.0})
			next_at += spacing
		travelled += length
	if bool(params.get("include_end", true)) and not points.is_empty():
		var end: Vector3 = control[control.size() - 1]
		if (points[points.size() - 1]["pos"] as Vector3).distance_to(end) > 0.001:
			points.append({"pos": end, "yaw": 0.0, "scale": 1.0,
				"height": end.y, "slope": 0.0})
	return _points_result(points,
		"SplinePath: %d point(s), %.1fm" % [points.size(), travelled])


static func _filter(params: Dictionary, input: Dictionary,
		field: Dictionary) -> Dictionary:
	var min_h := float(params.get("min_height", -1000.0))
	var max_h := float(params.get("max_height", 1000.0))
	var max_slope := float(params.get("max_slope_deg", 45.0))
	var kept: Array = []
	for point in input["points"]:
		var p: Vector3 = point["pos"]
		var height := float(point["height"])
		var slope := float(point["slope"])
		if not field.is_empty():
			height = _sample_height(field, p.x, p.z)
			slope = _sample_slope_deg(field, p.x, p.z)
			if not _sample_mask(field, p.x, p.z):
				continue
		if height < min_h or height > max_h or slope > max_slope:
			continue
		var copy: Dictionary = point.duplicate()
		copy["height"] = height
		copy["slope"] = slope
		kept.append(copy)
	return _points_result(kept, "Filter: kept %d/%d point(s)" % [
		kept.size(), input["points"].size()])


static func _jitter(params: Dictionary, input: Dictionary) -> Dictionary:
	var rng := RandomNumberGenerator.new()
	rng.seed = int(params.get("seed", 1))
	var amount := float(params.get("position_amount", 0.5))
	var yaw_amount := float(params.get("yaw_amount", 0.5))
	var scale_range: Array = params.get("scale_range", [0.8, 1.2])
	var out: Array = []
	for point in input["points"]:
		var copy: Dictionary = point.duplicate()
		var p: Vector3 = point["pos"]
		copy["pos"] = Vector3(
			p.x + rng.randf_range(-amount, amount), p.y,
			p.z + rng.randf_range(-amount, amount))
		copy["yaw"] = float(point["yaw"]) \
			+ rng.randf_range(-yaw_amount, yaw_amount)
		copy["scale"] = float(point["scale"]) * rng.randf_range(
			float(scale_range[0]), float(scale_range[1]))
		out.append(copy)
	return _points_result(out, "Jitter: %d point(s)" % out.size())
