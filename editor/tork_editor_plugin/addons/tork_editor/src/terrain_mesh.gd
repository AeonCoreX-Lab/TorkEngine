@tool
extends Node3D
## Chunked 3D terrain node: the GPU-upload consumer of the
## tork_terrain model in the editor and at runtime.
##
## - The heightfield is split into square chunks
##   (`chunk_samples` grid steps each, LOD step `1 << lod`),
##   one `ArrayMesh` + `MeshInstance3D` per chunk with an apron
##   (skirt) ring hiding inter-LOD cracks — the same scheme as
##   Rust `tork_terrain::chunk`, normals/splat from full
##   resolution so lighting does not pop across LODs.
## - Only dirty chunks rebuild: a brush dab marks the chunks
##   under its footprint (border/normal neighbours included,
##   mirroring `gpu_upload::DirtyChunks::mark_sample`), and
##   `flush_dirty` rebuilds at most a budgeted number per call.
##   Undo/redo mark the whole stroke footprint dirty again.
## - Paint layers shade through two RGBA splat textures
##   (layers 0-3 and 4-7) sampled by terrain UV in a spatial
##   shader; layer colours are uniforms. Sculpt dabs never
##   touch the splat textures; paint dabs refresh them once per
##   flush (full-texture update — Godot exposes no partial
##   ImageTexture update; at 512x512 that is 1 MiB per texture).
## - Grass preview points become one `MultiMesh` of tapered
##   blades (one draw call), and an optional `StaticBody3D`
##   with `HeightMapShape3D` gives real physics collision that
##   follows sculpting (refreshed on stroke end, not per dab).
##
## Runtime use: set `terrain_json_path` to an exported
## tork_terrain.json and the node builds itself in `_ready`.
## In the editor the Tork Terrain dock shares its live model
## via `set_model`, so 2D-canvas and 3D-viewport brushes edit
## the same terrain. Layout stays Godot's; this is a scene
## node, not an editor-layout change. Desktop + Android: the
## same node, no platform branches.

const TerrainModel := preload(
    "res://addons/tork_editor/src/terrain_model.gd")

const LAYER_COLORS: Array[Color] = [
    Color("4a7c3a"), Color("7a5a38"), Color("6e7683"),
    Color("c2a15c"), Color("e8edf2"), Color("4c3a28"),
    Color("8a8d90"), Color("3a6b4f"),
]

const SPLAT_SHADER := """
shader_type spatial;
render_mode diffuse_lambert, specular_schlick_ggx;
uniform sampler2D splat_a : filter_linear, repeat_disable;
uniform sampler2D splat_b : filter_linear, repeat_disable;
uniform vec4 layer_color_0 : source_color = vec4(0.29, 0.49, 0.23, 1.0);
uniform vec4 layer_color_1 : source_color = vec4(0.48, 0.35, 0.22, 1.0);
uniform vec4 layer_color_2 : source_color = vec4(0.43, 0.46, 0.51, 1.0);
uniform vec4 layer_color_3 : source_color = vec4(0.76, 0.63, 0.36, 1.0);
uniform vec4 layer_color_4 : source_color = vec4(0.91, 0.93, 0.95, 1.0);
uniform vec4 layer_color_5 : source_color = vec4(0.30, 0.23, 0.16, 1.0);
uniform vec4 layer_color_6 : source_color = vec4(0.54, 0.55, 0.56, 1.0);
uniform vec4 layer_color_7 : source_color = vec4(0.23, 0.42, 0.31, 1.0);
uniform float roughness : hint_range(0.0, 1.0) = 0.92;
void fragment() {
    vec4 a = texture(splat_a, UV);
    vec4 b = texture(splat_b, UV);
    vec3 albedo = a.r * layer_color_0.rgb + a.g * layer_color_1.rgb
        + a.b * layer_color_2.rgb + a.a * layer_color_3.rgb
        + b.r * layer_color_4.rgb + b.g * layer_color_5.rgb
        + b.b * layer_color_6.rgb + b.a * layer_color_7.rgb;
    float total = a.r + a.g + a.b + a.a + b.r + b.g + b.b + b.a;
    ALBEDO = albedo / max(total, 0.001);
    ROUGHNESS = roughness;
}
"""

@export var terrain_json_path := ""
@export var chunk_samples := 32
@export var apron_depth := 2.0
@export var collision_enabled := true
## Distance inside which chunks stay at LOD 0; doubles per level.
@export var lod0_distance := 64.0
@export var max_lod := 3

var model: RefCounted

var _chunks: Dictionary = {} # Vector2i -> {instance, lod}
var _dirty: Dictionary = {} # Vector2i -> true
var _splat_dirty := true
var _material: ShaderMaterial
var _splat_images: Array = []
var _splat_textures: Array = []
var _grass_instance: MultiMeshInstance3D
var _body: StaticBody3D
var _lod_timer := 0.0

var stats := {
    "chunk_rebuilds": 0,
    "last_flush_chunks": 0,
    "splat_refreshes": 0,
    "collision_refreshes": 0,
    "grass_instances": 0,
}


func _ready() -> void:
    if model == null and not terrain_json_path.is_empty() \
            and FileAccess.file_exists(terrain_json_path):
        var loaded = TerrainModel.new(2, 2, 1.0, 1)
        if loaded.from_json(
                FileAccess.get_file_as_string(terrain_json_path)) == "":
            set_model(loaded)


func _process(delta: float) -> void:
    # Runtime LOD follows the active camera; in the editor the
    # brush controller drives update_lod_for_position instead
    # (the edited scene has no current camera of its own).
    if Engine.is_editor_hint() or model == null:
        return
    _lod_timer += delta
    if _lod_timer < 0.25:
        return
    _lod_timer = 0.0
    var camera := get_viewport().get_camera_3d()
    if camera != null:
        update_lod_for_position(
            to_local(camera.global_position))


## Share a live model (editor dock) or adopt a loaded one.
## Rebuilds the chunk grid from scratch; chunk instances are
## children named TorkChunk_x_z so the scene tree stays readable.
func set_model(p_model: RefCounted) -> void:
    model = p_model
    for key in _chunks:
        var instance: MeshInstance3D = _chunks[key]["instance"]
        if is_instance_valid(instance):
            remove_child(instance)
            instance.queue_free()
    _chunks.clear()
    _dirty.clear()
    _splat_dirty = true
    if model == null:
        return
    _ensure_material()
    var grid := chunk_grid()
    for cz in grid.y:
        for cx in grid.x:
            var instance := MeshInstance3D.new()
            instance.name = "TorkChunk_%d_%d" % [cx, cz]
            instance.material_override = _material
            add_child(instance)
            _chunks[Vector2i(cx, cz)] = {
                "instance": instance, "lod": 0}
            _dirty[Vector2i(cx, cz)] = true
    flush_dirty()
    refresh_collision()


func chunk_grid() -> Vector2i:
    if model == null:
        return Vector2i.ZERO
    var cs := maxi(chunk_samples, 1)
    return Vector2i(
        int(ceil(float(model.width - 1) / float(cs))),
        int(ceil(float(model.depth - 1) / float(cs))))


func chunk_count() -> int:
    return _chunks.size()


func dirty_count() -> int:
    return _dirty.size()


func chunk_lod(coord: Vector2i) -> int:
    return int(_chunks.get(coord, {}).get("lod", -1))


func mark_all_dirty() -> void:
    for key in _chunks:
        _dirty[key] = true
    _splat_dirty = true


## Mark chunks under a world-space brush footprint dirty.
## Border samples are shared between chunks and samples next
## to a border feed the border normal, so the rect is padded
## by one cell and border chunks pull in their neighbours —
## the same rule as Rust DirtyChunks::mark_sample.
func mark_dirty_rect(center: Vector2, radius: float) -> void:
    if model == null:
        return
    var pad: float = model.cell_size
    var lo: Vector2 = model.world_to_grid(
        center.x - radius - pad, center.y - radius - pad)
    var hi: Vector2 = model.world_to_grid(
        center.x + radius + pad, center.y + radius + pad)
    var x_lo := clampi(int(floor(lo.x)), 0, model.width - 1)
    var z_lo := clampi(int(floor(lo.y)), 0, model.depth - 1)
    var x_hi := clampi(int(ceil(hi.x)), 0, model.width - 1)
    var z_hi := clampi(int(ceil(hi.y)), 0, model.depth - 1)
    for sample in [Vector2i(x_lo, z_lo), Vector2i(x_hi, z_lo),
            Vector2i(x_lo, z_hi), Vector2i(x_hi, z_hi)]:
        _mark_sample(sample.x, sample.y)
    var cs := maxi(chunk_samples, 1)
    for cz in range(z_lo / cs, z_hi / cs + 1):
        for cx in range(x_lo / cs, x_hi / cs + 1):
            if _chunks.has(Vector2i(cx, cz)):
                _dirty[Vector2i(cx, cz)] = true


func _mark_sample(sx: int, sz: int) -> void:
    var cs := maxi(chunk_samples, 1)
    var grid := chunk_grid()
    var base := Vector2i(
        mini(sx / cs, grid.x - 1), mini(sz / cs, grid.y - 1))
    var cols := [base.x]
    if sx % cs <= 1 and base.x > 0 and sx + 1 < model.width:
        cols.append(base.x - 1)
    if sx % cs + 1 >= cs and base.x + 1 < grid.x:
        cols.append(base.x + 1)
    var rows := [base.y]
    if sz % cs <= 1 and base.y > 0 and sz + 1 < model.depth:
        rows.append(base.y - 1)
    if sz % cs + 1 >= cs and base.y + 1 < grid.y:
        rows.append(base.y + 1)
    for cz in rows:
        for cx in cols:
            if _chunks.has(Vector2i(cx, cz)):
                _dirty[Vector2i(cx, cz)] = true


func mark_splat_dirty() -> void:
    _splat_dirty = true


## Rebuild dirty chunks, at most `budget` of them (sorted for
## determinism); the rest stay dirty for the next call/frame.
## Returns how many chunks were rebuilt.
func flush_dirty(budget: int = 1024) -> int:
    if model == null:
        return 0
    var keys := _dirty.keys()
    keys.sort_custom(func(a: Vector2i, b: Vector2i) -> bool:
        return a.y < b.y or (a.y == b.y and a.x < b.x))
    var rebuilt := 0
    for key in keys:
        if rebuilt >= maxi(budget, 1):
            break
        _rebuild_chunk(key)
        _dirty.erase(key)
        rebuilt += 1
    if _splat_dirty:
        _refresh_splat()
        _splat_dirty = false
    stats["last_flush_chunks"] = rebuilt
    return rebuilt


## Re-LOD chunks by distance from `local_pos` (terrain-local
## space); changed chunks rebuild immediately. Returns the
## number of chunks whose LOD changed.
func update_lod_for_position(local_pos: Vector3) -> int:
    if model == null:
        return 0
    var changed := 0
    for key in _chunks:
        var centre := _chunk_centre(key)
        var distance := Vector2(
            centre.x - local_pos.x,
            centre.z - local_pos.z).length()
        var lod := 0
        var limit := maxf(lod0_distance, 1.0)
        while distance > limit and lod < max_lod:
            lod += 1
            limit *= 2.0
        # LOD step must divide the chunk size.
        while lod > 0 and chunk_samples % (1 << lod) != 0:
            lod -= 1
        if lod != int(_chunks[key]["lod"]):
            _chunks[key]["lod"] = lod
            _dirty[key] = true
            changed += 1
    if changed > 0:
        flush_dirty()
    return changed


func _chunk_centre(coord: Vector2i) -> Vector3:
    var cs := maxi(chunk_samples, 1)
    var gx := mini(coord.x * cs + cs / 2, model.width - 1)
    var gz := mini(coord.y * cs + cs / 2, model.depth - 1)
    var world: Vector2 = model.grid_to_world(gx, gz)
    return Vector3(world.x, model.height_at(gx, gz), world.y)


func _ensure_material() -> void:
    if _material != null:
        return
    var shader := Shader.new()
    shader.code = SPLAT_SHADER
    _material = ShaderMaterial.new()
    _material.shader = shader
    for i in LAYER_COLORS.size():
        _material.set_shader_parameter(
            "layer_color_%d" % i, LAYER_COLORS[i])


func _refresh_splat() -> void:
    _ensure_material()
    var layers: int = model.layers()
    for half in 2:
        var image := Image.create(
            model.width, model.depth, false, Image.FORMAT_RGBA8)
        for z in model.depth:
            for x in model.width:
                var weights: Array = model.weights_at(x, z)
                var colour := Color(0, 0, 0, 0)
                for channel in 4:
                    var layer := half * 4 + channel
                    if layer < layers:
                        colour[channel] = float(weights[layer])
                image.set_pixel(x, z, colour)
        if half < _splat_textures.size() \
                and _splat_textures[half] != null \
                and _splat_images[half].get_size() \
                    == image.get_size():
            _splat_images[half] = image
            _splat_textures[half].update(image)
        else:
            while _splat_textures.size() <= half:
                _splat_textures.append(null)
                _splat_images.append(null)
            _splat_images[half] = image
            _splat_textures[half] = \
                ImageTexture.create_from_image(image)
        _material.set_shader_parameter(
            "splat_a" if half == 0 else "splat_b",
            _splat_textures[half])
    stats["splat_refreshes"] += 1


func _normal_at(x: int, z: int) -> Vector3:
    var xl := maxi(x - 1, 0)
    var xr := mini(x + 1, model.width - 1)
    var zd := maxi(z - 1, 0)
    var zu := mini(z + 1, model.depth - 1)
    var dx: float = (model.height_at(xr, z) - model.height_at(xl, z)) \
        / (float(xr - xl) * model.cell_size)
    var dz: float = (model.height_at(x, zu) - model.height_at(x, zd)) \
        / (float(zu - zd) * model.cell_size)
    return Vector3(-dx, 1.0, -dz).normalized()


func _axis_samples(start: int, end: int, step: int) -> Array[int]:
    var out: Array[int] = []
    var value := start
    while value < end:
        out.append(value)
        value += step
    out.append(end)
    return out


## Build one chunk ArrayMesh (surface + apron ring). Mirrors
## Rust build_chunk_mesh winding: counter-clockwise from above.
func build_chunk_arrays(coord: Vector2i, lod: int) -> Array:
    var cs := maxi(chunk_samples, 1)
    var step := 1 << clampi(lod, 0, 10)
    var gx0 := coord.x * cs
    var gz0 := coord.y * cs
    var gx1 := mini(gx0 + cs, model.width - 1)
    var gz1 := mini(gz0 + cs, model.depth - 1)
    var cols := _axis_samples(gx0, gx1, step)
    var rows := _axis_samples(gz0, gz1, step)
    var nx := cols.size()
    var nz := rows.size()
    var vertices := PackedVector3Array()
    var normals := PackedVector3Array()
    var uvs := PackedVector2Array()
    var indices := PackedInt32Array()
    var push_vertex := func(gx: int, gz: int, drop: float) -> void:
        var world: Vector2 = model.grid_to_world(gx, gz)
        vertices.append(Vector3(
            world.x, model.height_at(gx, gz) - drop, world.y))
        normals.append(_normal_at(gx, gz))
        uvs.append(Vector2(
            float(gx) / float(model.width - 1),
            float(gz) / float(model.depth - 1)))
    for gz in rows:
        for gx in cols:
            push_vertex.call(gx, gz, 0.0)
    for r in nz - 1:
        for c in nx - 1:
            var a := r * nx + c
            var b := a + 1
            var cc := a + nx
            var d := cc + 1
            indices.append_array([a, cc, b, b, cc, d])
    if apron_depth > 0.0 and nx > 1 and nz > 1:
        var border: Array = [] # [gx, gz, surface_index]
        for c in nx:
            border.append([cols[c], rows[0], c])
        for r in range(1, nz):
            border.append([cols[nx - 1], rows[r],
                r * nx + nx - 1])
        for c in range(nx - 2, -1, -1):
            border.append([cols[c], rows[nz - 1],
                (nz - 1) * nx + c])
        for r in range(nz - 2, 0, -1):
            border.append([cols[0], rows[r], r * nx])
        var apron_start := vertices.size()
        for entry in border:
            push_vertex.call(entry[0], entry[1], apron_depth)
        var count := border.size()
        for i in count:
            var j := (i + 1) % count
            var top_i: int = border[i][2]
            var top_j: int = border[j][2]
            var bot_i := apron_start + i
            var bot_j := apron_start + j
            indices.append_array(
                [top_i, bot_i, top_j, top_j, bot_i, bot_j])
    var arrays := []
    arrays.resize(Mesh.ARRAY_MAX)
    arrays[Mesh.ARRAY_VERTEX] = vertices
    arrays[Mesh.ARRAY_NORMAL] = normals
    arrays[Mesh.ARRAY_TEX_UV] = uvs
    arrays[Mesh.ARRAY_INDEX] = indices
    return arrays


func _rebuild_chunk(coord: Vector2i) -> void:
    var entry: Dictionary = _chunks[coord]
    var mesh := ArrayMesh.new()
    mesh.add_surface_from_arrays(
        Mesh.PRIMITIVE_TRIANGLES,
        build_chunk_arrays(coord, int(entry["lod"])))
    var instance: MeshInstance3D = entry["instance"]
    instance.mesh = mesh
    # Bounds must cover the apron drop or the chunk can be
    # frustum-culled while its skirt is still visible.
    var aabb := mesh.get_aabb()
    aabb.position.y -= apron_depth
    aabb.size.y += apron_depth
    instance.custom_aabb = aabb
    stats["chunk_rebuilds"] += 1


## Physics collision from the heightfield. Refreshed on stroke
## end / import / new terrain, never per dab.
func refresh_collision() -> void:
    if model == null or not collision_enabled:
        if _body != null:
            _body.queue_free()
            _body = null
        return
    if _body == null:
        _body = StaticBody3D.new()
        _body.name = "TorkTerrainCollision"
        add_child(_body)
        var shape_node := CollisionShape3D.new()
        shape_node.name = "HeightMap"
        _body.add_child(shape_node)
    var shape := HeightMapShape3D.new()
    shape.map_width = model.width
    shape.map_depth = model.depth
    var data := PackedFloat32Array()
    data.resize(model.width * model.depth)
    for z in model.depth:
        for x in model.width:
            data[z * model.width + x] = model.height_at(x, z)
    shape.map_data = data
    var shape_node: CollisionShape3D = _body.get_child(0)
    shape_node.shape = shape
    # HeightMapShape3D samples are unit-spaced centred on the
    # origin; scale/offset them onto the terrain grid.
    shape_node.scale = Vector3(
        model.cell_size, 1.0, model.cell_size)
    var extent: Vector2 = model.world_extent()
    shape_node.position = Vector3(
        model.origin.x + extent.x * 0.5, 0.0,
        model.origin.y + extent.y * 0.5)
    stats["collision_refreshes"] += 1


## One MultiMesh draw call for grass instances (world points
## from the model's scatter). Deterministic per-instance yaw
## and scale from the index, so previews do not shimmer
## between rebuilds. Empty points clear the grass.
func set_grass(points: Array) -> void:
    if _grass_instance != null:
        remove_child(_grass_instance)
        _grass_instance.queue_free()
        _grass_instance = null
    stats["grass_instances"] = points.size()
    if points.is_empty():
        return
    var blade := ArrayMesh.new()
    var arrays := []
    arrays.resize(Mesh.ARRAY_MAX)
    # Two crossed tapered quads, base at y=0, tip at y=0.55.
    var verts := PackedVector3Array()
    var norms := PackedVector3Array()
    var cols := PackedColorArray()
    var idx := PackedInt32Array()
    for quad in 2:
        var dir := Vector3(1, 0, 0) if quad == 0 \
            else Vector3(0, 0, 1)
        var base := verts.size()
        verts.append_array([
            -dir * 0.06, dir * 0.06,
            dir * 0.015 + Vector3(0, 0.55, 0),
            -dir * 0.015 + Vector3(0, 0.55, 0)])
        for i in 4:
            norms.append(Vector3.UP)
            cols.append(Color("4a7c3a") if i < 2
                else Color("6fa34f"))
        idx.append_array([base, base + 1, base + 2,
            base, base + 2, base + 3,
            base + 2, base + 1, base,
            base + 3, base + 2, base])
    arrays[Mesh.ARRAY_VERTEX] = verts
    arrays[Mesh.ARRAY_NORMAL] = norms
    arrays[Mesh.ARRAY_COLOR] = cols
    arrays[Mesh.ARRAY_INDEX] = idx
    blade.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
    var material := StandardMaterial3D.new()
    material.vertex_color_use_as_albedo = true
    material.cull_mode = BaseMaterial3D.CULL_DISABLED
    blade.surface_set_material(0, material)
    var multimesh := MultiMesh.new()
    multimesh.transform_format = MultiMesh.TRANSFORM_3D
    multimesh.mesh = blade
    multimesh.instance_count = points.size()
    for i in points.size():
        var hash_value := float(
            (i * 2654435761) % 1000) / 1000.0
        var basis := Basis(Vector3.UP, hash_value * TAU) \
            .scaled(Vector3.ONE * (0.8 + hash_value * 0.5))
        multimesh.set_instance_transform(
            i, Transform3D(basis, points[i]))
    _grass_instance = MultiMeshInstance3D.new()
    _grass_instance.name = "TorkTerrainGrass"
    _grass_instance.multimesh = multimesh
    add_child(_grass_instance)


func grass_instance_count() -> int:
    return int(stats["grass_instances"])
