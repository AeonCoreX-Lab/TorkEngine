@tool
extends RefCounted
## Pure editor model mirroring modules/tork_terrain (the Rust
## authoring core is the ground truth): heightfield + up to 8
## splat paint layers whose weights always sum to 1, circular
## brush dabs with constant/linear/smooth falloff, sculpt modes
## raise/lower/smooth/flatten, paint blending, stroke-coalesced
## command undo/redo with sparse deltas, and deterministic
## region grass scatter filtered by slope/height/paint.
##
## Honest scope, same as the PCG/Sequencer docks: tork_terrain
## has no serialisation yet, so the JSON here is the editor
## interchange document (field names mirror the Rust types) a
## future Rust loader reads. This model edits that document in
## the editor; it does not upload to the GPU, write Terrain3D
## files, or claim to be the Rust evaluator bit-for-bit
## (grass hash differs; counts/shapes are representative).

const MAX_LAYERS := 8
const MAX_GRID := 512
const MODES: Array[String] = ["raise", "lower", "smooth", "flatten", "paint"]
const FALLOFFS: Array[String] = ["constant", "linear", "smooth"]
const DEFAULT_LAYER_NAMES: Array[String] = [
    "grass", "dirt", "rock", "sand", "snow", "mud", "gravel", "moss"]

var width := 65
var depth := 65
var cell_size := 1.0
var origin := Vector2.ZERO
var layer_names: Array[String] = []
var heights: Array[float] = []
## Flat paint weights: index (z * width + x) * layers + layer.
var weights: Array[float] = []
var history_limit := 64

var _undo_stack: Array = []
var _redo_stack: Array = []
var _stroke: Dictionary = {}
var _in_stroke := false


func _init(p_width: int = 65, p_depth: int = 65,
        p_cell_size: float = 1.0, layers: int = 4) -> void:
    reset(p_width, p_depth, p_cell_size, layers)


## (Re)create a flat terrain. Returns "" or an error string;
## on error the previous terrain is untouched.
func reset(p_width: int, p_depth: int, p_cell_size: float,
        layers: int) -> String:
    if p_width < 2 or p_depth < 2 or p_width > MAX_GRID \
            or p_depth > MAX_GRID:
        return "grid must be 2..%d samples per side" % MAX_GRID
    if not is_finite(p_cell_size) or p_cell_size <= 0.0:
        return "cell size must be finite and > 0"
    if layers < 1 or layers > MAX_LAYERS:
        return "paint layers must be 1..%d" % MAX_LAYERS
    width = p_width
    depth = p_depth
    cell_size = p_cell_size
    origin = Vector2.ZERO
    layer_names.clear()
    for i in layers:
        layer_names.append(DEFAULT_LAYER_NAMES[i])
    heights.clear()
    heights.resize(width * depth)
    weights.clear()
    weights.resize(width * depth * layers)
    for i in width * depth:
        weights[i * layers] = 1.0
    _undo_stack.clear()
    _redo_stack.clear()
    _stroke = {}
    _in_stroke = false
    return ""


func layers() -> int:
    return layer_names.size()


func index(x: int, z: int) -> int:
    return z * width + x


func height_at(x: int, z: int) -> float:
    return heights[index(clampi(x, 0, width - 1),
        clampi(z, 0, depth - 1))]


func world_to_grid(wx: float, wz: float) -> Vector2:
    return Vector2((wx - origin.x) / cell_size,
        (wz - origin.y) / cell_size)


func grid_to_world(x: int, z: int) -> Vector2:
    return origin + Vector2(x, z) * cell_size


func world_extent() -> Vector2:
    return Vector2(width - 1, depth - 1) * cell_size


## Bilinear height sample, clamped at the borders (mirrors
## Heightfield::sample_height).
func sample_height(wx: float, wz: float) -> float:
    var g := world_to_grid(wx, wz)
    var gx := clampf(g.x, 0.0, float(width - 1))
    var gz := clampf(g.y, 0.0, float(depth - 1))
    var x0 := int(floor(gx))
    var z0 := int(floor(gz))
    var x1 := mini(x0 + 1, width - 1)
    var z1 := mini(z0 + 1, depth - 1)
    var tx := gx - float(x0)
    var tz := gz - float(z0)
    var top := lerpf(heights[index(x0, z0)],
        heights[index(x1, z0)], tx)
    var bottom := lerpf(heights[index(x0, z1)],
        heights[index(x1, z1)], tx)
    return lerpf(top, bottom, tz)


## Slope angle in radians at a world point (central differences
## on the full-resolution grid, like normal_at/slope_at_world).
func slope_at_world(wx: float, wz: float) -> float:
    var e := cell_size
    var dx := (sample_height(wx + e, wz)
        - sample_height(wx - e, wz)) / (2.0 * e)
    var dz := (sample_height(wx, wz + e)
        - sample_height(wx, wz - e)) / (2.0 * e)
    return atan(sqrt(dx * dx + dz * dz))


func weights_at(x: int, z: int) -> Array[float]:
    var out: Array[float] = []
    var base := index(x, z) * layers()
    for layer in layers():
        out.append(weights[base + layer])
    return out


func dominant_layer(x: int, z: int) -> int:
    var best := 0
    var base := index(x, z) * layers()
    for layer in range(1, layers()):
        if weights[base + layer] > weights[base + best]:
            best = layer
    return best


static func falloff_weight(falloff: String, t: float) -> float:
    var c := clampf(t, 0.0, 1.0)
    match falloff:
        "constant":
            return 1.0
        "linear":
            return 1.0 - c
        _:
            var s := 1.0 - c
            return s * s * (3.0 - 2.0 * s)


func _validate_brush(center: Vector2, radius: float,
        strength: float, falloff: String) -> String:
    if not center.is_finite():
        return "brush centre must be finite"
    if not is_finite(radius) or radius <= 0.0:
        return "brush radius must be finite and > 0"
    if not is_finite(strength) or strength < 0.0:
        return "brush strength must be finite and >= 0"
    if not FALLOFFS.has(falloff):
        return "unknown falloff: " + falloff
    return ""


func _affected(center: Vector2, radius: float,
        falloff: String) -> Array:
    var out: Array = []
    var cg := world_to_grid(center.x, center.y)
    var r_cells := radius / cell_size
    var x_lo := maxi(int(floor(cg.x - r_cells)), 0)
    var z_lo := maxi(int(floor(cg.y - r_cells)), 0)
    var x_hi := mini(int(ceil(cg.x + r_cells)), width - 1)
    var z_hi := mini(int(ceil(cg.y + r_cells)), depth - 1)
    if x_hi < x_lo or z_hi < z_lo:
        return out
    for z in range(z_lo, z_hi + 1):
        for x in range(x_lo, x_hi + 1):
            var w := grid_to_world(x, z)
            var d := w.distance_to(center)
            if d <= radius:
                var weight := falloff_weight(falloff, d / radius)
                if weight > 0.0:
                    out.append([x, z, weight])
    return out


## One brush dab. mode is a MODES entry; layer/flatten_target
## are used by paint/flatten. Returns {ok, error, changed}.
## Outside a stroke each dab is its own undo step.
func dab(center: Vector2, radius: float, strength: float,
        falloff: String, mode: String, layer: int = 0,
        flatten_target: float = 0.0) -> Dictionary:
    var err := _validate_brush(center, radius, strength, falloff)
    if err != "":
        return {"ok": false, "error": err, "changed": 0}
    if not MODES.has(mode):
        return {"ok": false, "error": "unknown mode: " + mode,
            "changed": 0}
    if mode == "paint" and (layer < 0 or layer >= layers()):
        return {"ok": false,
            "error": "paint layer out of range: %d" % layer,
            "changed": 0}
    if mode == "flatten" and not is_finite(flatten_target):
        return {"ok": false,
            "error": "flatten target must be finite", "changed": 0}
    var own_stroke := not _in_stroke
    if own_stroke:
        begin_stroke()
    var affected := _affected(center, radius, falloff)
    var changed := 0
    if mode == "paint":
        for cell in affected:
            var x: int = cell[0]
            var z: int = cell[1]
            var amount := clampf(strength * float(cell[2]),
                0.0, 1.0)
            if amount <= 0.0:
                continue
            var before := weights_at(x, z)
            _blend_toward(x, z, layer, amount)
            var after := weights_at(x, z)
            if before != after:
                _record_paint(x, z, before, after)
                changed += 1
    else:
        # Smooth reads the pre-dab field only (no scan bias).
        var mean := 0.0
        if mode == "smooth" and not affected.is_empty():
            for cell in affected:
                mean += heights[index(cell[0], cell[1])]
            mean /= float(affected.size())
        for cell in affected:
            var idx := index(cell[0], cell[1])
            var before := heights[idx]
            var amount := strength * float(cell[2])
            var after := before
            match mode:
                "raise":
                    after = before + amount
                "lower":
                    after = before - amount
                "smooth":
                    after = before + (mean - before) \
                        * clampf(amount, 0.0, 1.0)
                "flatten":
                    after = before + (flatten_target - before) \
                        * clampf(amount, 0.0, 1.0)
            if is_finite(after) and absf(after - before) > 0.000001:
                heights[idx] = after
                _record_height(idx, before, after)
                changed += 1
    if own_stroke:
        end_stroke()
    return {"ok": true, "error": "", "changed": changed}


## Blend one sample toward full coverage of `layer`, scaling
## the others proportionally; weights keep summing to 1
## (mirrors PaintLayers::blend_toward).
func _blend_toward(x: int, z: int, layer: int,
        amount: float) -> void:
    var base := index(x, z) * layers()
    var current := weights[base + layer]
    var target := current + (1.0 - current) * amount
    var rest := 1.0 - current
    var scale := 0.0
    if rest > 0.000001:
        scale = (1.0 - target) / rest
    for i in layers():
        if i == layer:
            weights[base + i] = target
        else:
            weights[base + i] *= scale
    _renormalise(x, z)


func _renormalise(x: int, z: int) -> void:
    var base := index(x, z) * layers()
    var sum := 0.0
    for i in layers():
        weights[base + i] = maxf(weights[base + i], 0.0)
        sum += weights[base + i]
    if sum <= 0.000001:
        for i in layers():
            weights[base + i] = 1.0 if i == 0 else 0.0
        return
    for i in layers():
        weights[base + i] /= sum


# --- Stroke-coalesced undo (mirrors command::TerrainEditor) ---

func begin_stroke() -> void:
    if _in_stroke:
        return
    _in_stroke = true
    _stroke = {"heights": {}, "paint": {}}


## Ends a stroke; returns how many samples it touched. A stroke
## that changed nothing (or netted to no change) is dropped.
func end_stroke() -> int:
    if not _in_stroke:
        return 0
    _in_stroke = false
    var command := {"heights": {}, "paint": {}}
    var touched := 0
    for idx in _stroke["heights"]:
        var pair: Array = _stroke["heights"][idx]
        if absf(float(pair[1]) - float(pair[0])) > 0.000001:
            command["heights"][idx] = pair
            touched += 1
    for key in _stroke["paint"]:
        var pair: Array = _stroke["paint"][key]
        if pair[0] != pair[1]:
            command["paint"][key] = pair
            touched += 1
    _stroke = {}
    if touched == 0:
        return 0
    _undo_stack.append(command)
    while _undo_stack.size() > maxi(history_limit, 1):
        _undo_stack.pop_front()
    _redo_stack.clear()
    return touched


func _record_height(idx: int, before: float, after: float) -> void:
    if _stroke["heights"].has(idx):
        _stroke["heights"][idx][1] = after
    else:
        _stroke["heights"][idx] = [before, after]


func _record_paint(x: int, z: int, before: Array,
        after: Array) -> void:
    var key := index(x, z)
    if _stroke["paint"].has(key):
        _stroke["paint"][key][1] = after
    else:
        _stroke["paint"][key] = [before, after]


func can_undo() -> bool:
    return not _undo_stack.is_empty()


func can_redo() -> bool:
    return not _redo_stack.is_empty()


func undo_depth() -> int:
    return _undo_stack.size()


func redo_depth() -> int:
    return _redo_stack.size()


func undo() -> bool:
    if _undo_stack.is_empty():
        return false
    var command: Dictionary = _undo_stack.pop_back()
    _apply(command, 0)
    _redo_stack.append(command)
    return true


func redo() -> bool:
    if _redo_stack.is_empty():
        return false
    var command: Dictionary = _redo_stack.pop_back()
    _apply(command, 1)
    _undo_stack.append(command)
    return true


func _apply(command: Dictionary, side: int) -> void:
    for idx in command["heights"]:
        heights[idx] = float(command["heights"][idx][side])
    for key in command["paint"]:
        var values: Array = command["paint"][key][side]
        var base := int(key) * layers()
        for i in mini(values.size(), layers()):
            weights[base + i] = float(values[i])


## Summary for the dock status line and tests.
func stats() -> Dictionary:
    var lo := INF
    var hi := -INF
    var sum := 0.0
    for h in heights:
        lo = minf(lo, h)
        hi = maxf(hi, h)
        sum += h
    var coverage: Array[float] = []
    coverage.resize(layers())
    for z in depth:
        for x in width:
            coverage[dominant_layer(x, z)] += 1.0
    var total := float(width * depth)
    for i in layers():
        coverage[i] /= total
    return {
        "min_height": lo, "max_height": hi,
        "mean_height": sum / total,
        "layer_coverage": coverage,
        "undo_depth": undo_depth(), "redo_depth": redo_depth(),
    }


## Deterministic region grass preview (mirrors grass.rs
## filters; hash differs from Rust, so this is a preview of
## count/shape, not the cooked instance list). Options:
## density, seed, max_slope, min_height, max_height,
## paint_layer (-1 = any), min_paint_weight, max_instances,
## min_spacing. Returns {ok, error, count, points:[Vector3]}.
func scatter_grass(options: Dictionary = {}) -> Dictionary:
    var density := float(options.get("density", 4.0))
    var seed_value := int(options.get("seed", 1))
    var max_slope := float(options.get("max_slope", 0.6))
    var min_h := float(options.get("min_height", -INF))
    var max_h := float(options.get("max_height", INF))
    var paint_layer := int(options.get("paint_layer", 0))
    var min_weight := float(options.get("min_paint_weight", 0.5))
    var cap := int(options.get("max_instances", 20000))
    var min_spacing := float(options.get("min_spacing", 0.0))
    if not is_finite(density) or density < 0.0:
        return {"ok": false, "error": "grass density must be >= 0",
            "count": 0, "points": []}
    if paint_layer >= layers():
        return {"ok": false,
            "error": "grass paint layer out of range",
            "count": 0, "points": []}
    var extent := world_extent()
    var area := maxf(extent.x * extent.y, 0.0)
    var candidates := int(minf(density * area, 200000.0))
    var rng := RandomNumberGenerator.new()
    rng.seed = seed_value
    var points: Array = []
    var accepted: Array[Vector2] = []
    for i in candidates:
        if points.size() >= cap:
            break
        var wx := origin.x + rng.randf() * extent.x
        var wz := origin.y + rng.randf() * extent.y
        var h := sample_height(wx, wz)
        if h < min_h or h > max_h:
            continue
        if slope_at_world(wx, wz) > max_slope:
            continue
        if paint_layer >= 0:
            var g := world_to_grid(wx, wz)
            var gx := clampi(int(round(g.x)), 0, width - 1)
            var gz := clampi(int(round(g.y)), 0, depth - 1)
            var base := index(gx, gz) * layers()
            if weights[base + paint_layer] < min_weight:
                continue
        if min_spacing > 0.0:
            var too_close := false
            for other in accepted:
                if other.distance_squared_to(Vector2(wx, wz)) \
                        < min_spacing * min_spacing:
                    too_close = true
                    break
            if too_close:
                continue
        accepted.append(Vector2(wx, wz))
        points.append(Vector3(wx, h, wz))
    return {"ok": true, "error": "", "count": points.size(),
        "points": points, "candidates": candidates}


func to_dict() -> Dictionary:
    var height_rows: Array = []
    for z in depth:
        var row: Array = []
        for x in width:
            row.append(snappedf(heights[index(x, z)], 0.0001))
        height_rows.append(row)
    var paint_rows: Array = []
    for z in depth:
        var row: Array = []
        for x in width:
            var cell: Array = []
            for value in weights_at(x, z):
                cell.append(snappedf(value, 0.0001))
            row.append(cell)
        paint_rows.append(row)
    return {
        "version": 1,
        "kind": "tork_terrain",
        "width": width, "depth": depth,
        "cell_size": cell_size,
        "origin": [origin.x, origin.y],
        "layer_names": layer_names.duplicate(),
        "heights": height_rows,
        "paint": paint_rows,
    }


func to_json() -> String:
    return JSON.stringify(to_dict(), "  ")


## Import an interchange document. Returns "" on success;
## on error the current terrain is untouched (the document is
## fully validated into a scratch model first, then committed).
func from_json(text: String) -> String:
    var parsed: Variant = JSON.parse_string(text)
    if typeof(parsed) != TYPE_DICTIONARY:
        return "terrain document is not a JSON object"
    if int(parsed.get("version", 0)) != 1:
        return "unsupported terrain document version"
    var names: Array = parsed.get("layer_names", [])
    if names.size() < 1 or names.size() > MAX_LAYERS:
        return "layer_names must hold 1..%d names" % MAX_LAYERS
    var scratch = new(2, 2, 1.0, 1)
    var err: String = scratch.reset(
        int(parsed.get("width", 0)),
        int(parsed.get("depth", 0)),
        float(parsed.get("cell_size", 0.0)), names.size())
    if err != "":
        return err
    for i in names.size():
        var clean := String(names[i]).strip_edges()
        scratch.layer_names[i] = clean if not clean.is_empty() \
            else DEFAULT_LAYER_NAMES[i]
    var origin_value: Array = parsed.get("origin", [0, 0])
    if origin_value.size() == 2:
        scratch.origin = Vector2(float(origin_value[0]),
            float(origin_value[1]))
        if not scratch.origin.is_finite():
            return "terrain origin must be finite"
    var height_rows: Array = parsed.get("heights", [])
    if height_rows.size() != scratch.depth:
        return "heights must hold %d rows" % scratch.depth
    for z in scratch.depth:
        var row: Array = height_rows[z]
        if row.size() != scratch.width:
            return "height row %d must hold %d values" \
                % [z, scratch.width]
        for x in scratch.width:
            var value := float(row[x])
            if not is_finite(value):
                return "non-finite height at (%d, %d)" % [x, z]
            scratch.heights[scratch.index(x, z)] = value
    var paint_rows: Array = parsed.get("paint", [])
    if not paint_rows.is_empty():
        if paint_rows.size() != scratch.depth:
            return "paint must hold %d rows" % scratch.depth
        for z in scratch.depth:
            var row: Array = paint_rows[z]
            if row.size() != scratch.width:
                return "paint row %d must hold %d cells" \
                    % [z, scratch.width]
            for x in scratch.width:
                var cell: Array = row[x]
                var base := scratch.index(x, z) \
                    * scratch.layers()
                for i in scratch.layers():
                    scratch.weights[base + i] = \
                        float(cell[i]) if i < cell.size() else 0.0
                scratch._renormalise(x, z)
    width = scratch.width
    depth = scratch.depth
    cell_size = scratch.cell_size
    origin = scratch.origin
    layer_names = scratch.layer_names
    heights = scratch.heights
    weights = scratch.weights
    _undo_stack.clear()
    _redo_stack.clear()
    _stroke = {}
    _in_stroke = false
    return ""


## Starter terrain so the dock opens on something sculptable:
## a smooth hill painted grass/rock by height.
static func example() -> RefCounted:
    var model = new(65, 65, 1.0, 4)
    model.begin_stroke()
    model.dab(Vector2(32, 32), 22.0, 6.0, "smooth", "raise")
    model.dab(Vector2(18, 44), 12.0, 3.0, "smooth", "raise")
    model.dab(Vector2(32, 32), 10.0, 0.9, "smooth", "paint", 2)
    model.dab(Vector2(48, 16), 14.0, 0.8, "smooth", "paint", 1)
    model.end_stroke()
    model._undo_stack.clear()
    model._redo_stack.clear()
    return model
