extends RefCounted
## Far-impostor render submission on Godot: baked octahedral
## atlas + screen-space-error LOD cut -> instanced billboard
## batches (MultiMesh) the renderer draws.
##
## This is the Godot consumer of the contract in
## `modules/tork_crowdvat/src/impostor_submit.rs`; the
## selection math below mirrors `far_impostor.rs` exactly
## (same thresholds, same screen-error formula, same
## octahedral encode/grid, same hysteresis dead band), so a
## prop cut here is cut identically by the Rust submitter.
## The self-test asserts the mirror against known values.
##
## Object dictionaries:
##   {id, atlas_id, kind, position: Vector3, scale,
##    center: Vector3, radius_m, geometric_error_m,
##    cluster_error_m, has_cluster_lod, cols, rows,
##    alpha_threshold, tint: Color (optional)}
## `center`/`radius_m` are the descriptor bounding sphere;
## atlas textures come from the bake step
## (tork_vat_bake_rd.gd bake_impostor) keyed by atlas_id:
##   {atlas_id: {albedo_texture: RID,
##               normal_depth_texture: RID}}
##
## Every offered object lands in exactly one bucket of the
## result (batch instance / full_mesh / cluster_lod / culled /
## frustum_culled / dropped_over_cap), mirroring the Rust
## accounting. Nothing is silently dropped.

const BILLBOARD_SHADER := "res://shaders/impostor_billboard.gdshader"

const KIND_THRESHOLDS := {
	"terrain": {"max_error_px": 1.0, "cull_below_px": 1.0,
		"min_impostor_distance_m": 120.0,
		"hysteresis_ratio": 0.2},
	"prop": {"max_error_px": 1.5, "cull_below_px": 1.5,
		"min_impostor_distance_m": 60.0,
		"hysteresis_ratio": 0.2},
	"vegetation": {"max_error_px": 2.5, "cull_below_px": 2.0,
		"min_impostor_distance_m": 35.0,
		"hysteresis_ratio": 0.25},
	"crowd": {"max_error_px": 1.5, "cull_below_px": 1.0,
		"min_impostor_distance_m": 60.0,
		"hysteresis_ratio": 0.2},
}

const TIER_ORDER := {
	"full_mesh": 0, "cluster_lod": 1, "impostor": 2,
	"culled": 3,
}

var max_instances: int = 65536
var sort_front_to_back: bool = true

var _switchers: Dictionary = {} # id -> {tier, last_ratio}


static func focal_px(viewport_height_px: int,
		fov_y_rad: float) -> float:
	var fov := clampf(fov_y_rad, 0.05, PI - 0.05) \
			if is_finite(fov_y_rad) else PI / 3.0
	return float(maxi(viewport_height_px, 1)) \
			/ (2.0 * tan(fov * 0.5))


static func projected_px(world_len_m: float, distance_m: float,
		viewport_height_px: int, fov_y_rad: float) -> float:
	if not is_finite(world_len_m) or world_len_m <= 0.0:
		return 0.0
	var d := maxf(distance_m, 0.1) if is_finite(distance_m) \
			else 0.1
	return world_len_m * focal_px(viewport_height_px,
			fov_y_rad) / d


static func octa_encode(dir: Vector3) -> Vector2:
	var d := dir.normalized() if dir.length() > 1e-12 \
			else Vector3.UP
	var inv := 1.0 / (absf(d.x) + absf(d.y) + absf(d.z))
	var px := d.x * inv
	var py := d.y * inv
	var pz := d.z * inv
	if py < 0.0:
		var ox := px
		var oz := pz
		px = (1.0 - absf(oz)) * (1.0 if ox >= 0.0 else -1.0)
		pz = (1.0 - absf(ox)) * (1.0 if oz >= 0.0 else -1.0)
	return Vector2(px * 0.5 + 0.5, pz * 0.5 + 0.5)


static func octa_decode(uv: Vector2) -> Vector3:
	var px := uv.x * 2.0 - 1.0
	var pz := uv.y * 2.0 - 1.0
	var py := 1.0 - absf(px) - absf(pz)
	if py < 0.0:
		var ox := px
		var oz := pz
		px = (1.0 - absf(oz)) * (1.0 if ox >= 0.0 else -1.0)
		pz = (1.0 - absf(ox)) * (1.0 if oz >= 0.0 else -1.0)
	var v := Vector3(px, py, pz)
	return v.normalized() if v.length() > 1e-12 else Vector3.UP


static func grid_frame(uv: Vector2, cols: int,
		rows: int) -> Vector2i:
	var col := mini(int(clampf(uv.x, 0.0, 1.0)
			* float(maxi(cols, 1))), maxi(cols, 1) - 1)
	var row := mini(int(clampf(uv.y, 0.0, 1.0)
			* float(maxi(rows, 1))), maxi(rows, 1) - 1)
	return Vector2i(col, row)


## Tile selection for a view direction (object -> camera),
## identical to the baker's mapping.
static func select_tile(view_dir: Vector3, cols: int,
		rows: int) -> Dictionary:
	var uv := octa_encode(view_dir)
	var cell := grid_frame(uv, cols, rows)
	var tile_dir := octa_decode(Vector2(
			(float(cell.x) + 0.5) / float(maxi(cols, 1)),
			(float(cell.y) + 0.5) / float(maxi(rows, 1))))
	var dir := view_dir.normalized() \
			if view_dir.length() > 1e-12 else Vector3.UP
	return {
		"col": cell.x, "row": cell.y, "uv": uv,
		"tile_direction": tile_dir,
		"angular_error_rad": acos(clampf(
				dir.dot(tile_dir), -1.0, 1.0)),
	}


## Pure screen-error tier selection (no hysteresis),
## mirroring far_impostor::select_far_lod.
static func select_tier(radius_m: float, distance_m: float,
		cluster_error_m: float, impostor_error_m: float,
		has_cluster_lod: bool, thresholds: Dictionary,
		viewport_height_px: int, fov_y_rad: float) -> String:
	var diameter := projected_px(radius_m * 2.0, distance_m,
			viewport_height_px, fov_y_rad)
	if diameter < float(thresholds["cull_below_px"]):
		return "culled"
	var distance := maxf(distance_m, 0.0) \
			if is_finite(distance_m) else 0.0
	if distance >= float(thresholds["min_impostor_distance_m"]) \
			and projected_px(impostor_error_m, distance,
					viewport_height_px, fov_y_rad) \
					<= float(thresholds["max_error_px"]):
		return "impostor"
	if has_cluster_lod and projected_px(cluster_error_m,
			distance, viewport_height_px, fov_y_rad) \
			<= float(thresholds["max_error_px"]):
		return "cluster_lod"
	return "full_mesh"


func forget(object_id: int) -> void:
	_switchers.erase(object_id)


func tracked_objects() -> int:
	return _switchers.size()


## Build one frame of submission. `camera` is
## {position, viewport_height_px, fov_y_rad,
##  frustum_planes: Array[Plane] (optional)}.
## Returns {ok, error, batches, full_mesh_ids,
## cluster_lod_ids, culled_ids, frustum_culled_ids,
## dropped_over_cap_ids, stats}. Batches are
## {atlas_id, instances: [{object_id, center, radius_m,
## tile_col, tile_row, uv_rect: Vector4, alpha_threshold,
## crossfade, angular_error_rad, screen_diameter_px,
## distance_m, right, up, tint}]}.
func build(objects: Array, camera: Dictionary) -> Dictionary:
	var camera_position: Vector3 = camera.get(
			"position", Vector3.ZERO)
	if not camera_position.is_finite():
		return {"ok": false, "error": "bad camera position"}
	var viewport_height := int(camera.get(
			"viewport_height_px", 1080))
	var fov := float(camera.get("fov_y_rad", PI / 3.0))
	var planes: Array = camera.get("frustum_planes", [])
	var seen := {}
	for object in objects:
		var id := int(object.get("id", -1))
		if seen.has(id):
			return {"ok": false,
					"error": "duplicate impostor object id %d" % id}
		seen[id] = true
		var position: Vector3 = object.get(
				"position", Vector3.ZERO)
		var scale := float(object.get("scale", 1.0))
		if not position.is_finite() or not is_finite(scale) \
				or scale <= 0.0:
			return {"ok": false,
					"error": "object %d: bad transform" % id}
	for id in _switchers.keys():
		if not seen.has(id):
			_switchers.erase(id)

	var result := {
		"ok": true, "error": "", "batches": [],
		"full_mesh_ids": [], "cluster_lod_ids": [],
		"culled_ids": [], "frustum_culled_ids": [],
		"dropped_over_cap_ids": [],
	}
	var instances: Array = []
	for object in objects:
		var id := int(object["id"])
		var scale := float(object.get("scale", 1.0))
		var center: Vector3 = object.get("position",
				Vector3.ZERO) \
				+ object.get("center", Vector3.ZERO) * scale
		var radius := float(object.get("radius_m", 1.0)) * scale
		var frustum_culled := false
		for plane in planes:
			if (plane as Plane).distance_to(center) < -radius:
				frustum_culled = true
				break
		if frustum_culled:
			result["frustum_culled_ids"].append(id)
			continue
		var to_camera := camera_position - center
		var distance := to_camera.length()
		var thresholds: Dictionary = object.get("thresholds",
				KIND_THRESHOLDS.get(
						String(object.get("kind", "prop")),
						KIND_THRESHOLDS["prop"]))
		var impostor_error := float(object.get(
				"geometric_error_m", 0.0)) * scale
		var cluster_error := float(object.get(
				"cluster_error_m", 0.0)) * scale
		var has_cluster := bool(object.get(
				"has_cluster_lod", false))
		var raw := select_tier(radius, distance, cluster_error,
				impostor_error, has_cluster, thresholds,
				viewport_height, fov)
		var binding_error := impostor_error
		var error_ratio := projected_px(binding_error, distance,
				viewport_height, fov) \
				/ float(thresholds["max_error_px"])
		var state: Dictionary = _switchers.get(id,
				{"tier": raw, "last_ratio": error_ratio})
		var tier := _apply_hysteresis(String(state["tier"]), raw,
				error_ratio, radius, distance, thresholds,
				viewport_height, fov)
		state["tier"] = tier
		state["last_ratio"] = error_ratio
		_switchers[id] = state
		match tier:
			"full_mesh":
				result["full_mesh_ids"].append(id)
			"cluster_lod":
				result["cluster_lod_ids"].append(id)
			"culled":
				result["culled_ids"].append(id)
			"impostor":
				var view_dir := to_camera / distance \
						if distance > 1e-9 else Vector3.UP
				var cols := int(object.get("cols", 8))
				var rows := int(object.get("rows", 8))
				var tile := select_tile(view_dir, cols, rows)
				var basis := _billboard_basis(view_dir)
				var crossfade := _crossfade(error_ratio,
						float(thresholds["hysteresis_ratio"]))
				instances.append({
					"object_id": id,
					"atlas_id": int(object.get("atlas_id", 0)),
					"center": center,
					"radius_m": radius,
					"tile_col": tile["col"],
					"tile_row": tile["row"],
					"uv_rect": Vector4(
						float(tile["col"]) / float(maxi(cols, 1)),
						float(tile["row"]) / float(maxi(rows, 1)),
						float(tile["col"] + 1)
							/ float(maxi(cols, 1)),
						float(tile["row"] + 1)
							/ float(maxi(rows, 1))),
					"alpha_threshold": float(object.get(
							"alpha_threshold", 0.5)),
					"crossfade": crossfade,
					"angular_error_rad":
						tile["angular_error_rad"],
					"screen_diameter_px": projected_px(
							radius * 2.0, distance,
							viewport_height, fov),
					"distance_m": distance,
					"right": basis[0],
					"up": basis[1],
					"tint": object.get("tint", Color.WHITE),
				})
	if instances.size() > max_instances:
		instances.sort_custom(func(a: Dictionary,
				b: Dictionary) -> bool:
			if a["screen_diameter_px"] != b["screen_diameter_px"]:
				return a["screen_diameter_px"] \
						> b["screen_diameter_px"]
			return a["object_id"] < b["object_id"])
		var dropped: Array = instances.slice(max_instances)
		instances = instances.slice(0, max_instances)
		for instance in dropped:
			result["dropped_over_cap_ids"].append(
					instance["object_id"])
		result["dropped_over_cap_ids"].sort()
	instances.sort_custom(func(a: Dictionary,
			b: Dictionary) -> bool:
		if a["atlas_id"] != b["atlas_id"]:
			return a["atlas_id"] < b["atlas_id"]
		if a["distance_m"] != b["distance_m"]:
			return a["distance_m"] < b["distance_m"] \
					if sort_front_to_back \
					else a["distance_m"] > b["distance_m"]
		return a["object_id"] < b["object_id"])
	for instance in instances:
		var batches: Array = result["batches"]
		if not batches.is_empty() and batches[-1]["atlas_id"] \
				== instance["atlas_id"]:
			batches[-1]["instances"].append(instance)
		else:
			batches.append({"atlas_id": instance["atlas_id"],
					"instances": [instance]})
	result["stats"] = {
		"objects": objects.size(),
		"impostor_instances": instances.size(),
		"full_mesh": result["full_mesh_ids"].size(),
		"cluster_lod": result["cluster_lod_ids"].size(),
		"culled": result["culled_ids"].size(),
		"frustum_culled":
			result["frustum_culled_ids"].size(),
		"dropped_over_cap":
			result["dropped_over_cap_ids"].size(),
		"draw_calls": result["batches"].size(),
		"instance_bytes": instances.size() * 64,
	}
	return result


func _apply_hysteresis(current: String, raw: String,
		error_ratio: float, radius: float, distance: float,
		thresholds: Dictionary, viewport_height: int,
		fov: float) -> String:
	if raw == current:
		return current
	var ratio := clampf(float(thresholds["hysteresis_ratio"]),
			0.0, 0.9)
	var diameter := projected_px(radius * 2.0, distance,
			viewport_height, fov)
	var switch := false
	if int(TIER_ORDER[raw]) > int(TIER_ORDER[current]):
		if raw == "culled":
			switch = diameter < float(
					thresholds["cull_below_px"]) * (1.0 - ratio)
		else:
			switch = error_ratio < 1.0 - ratio
	else:
		if current == "culled":
			switch = diameter > float(
					thresholds["cull_below_px"]) * (1.0 + ratio)
		elif current == "impostor" and distance < float(
				thresholds["min_impostor_distance_m"]) \
				* (1.0 - ratio):
			switch = true
		else:
			switch = error_ratio > 1.0 + ratio
	return raw if switch else current


static func _crossfade(error_ratio: float,
		hysteresis_ratio: float) -> float:
	var r := maxf(hysteresis_ratio, 0.0001)
	return clampf((1.0 + r - error_ratio) / (2.0 * r),
			0.0, 1.0)


## Spherical billboard basis, identical construction to
## impostor_bake::basis_for_direction.
static func _billboard_basis(view_dir: Vector3) -> Array:
	var forward := -view_dir.normalized() \
			if view_dir.length() > 1e-12 else Vector3.DOWN
	var reference := Vector3(0, 0, 1) \
			if absf(forward.y) > 0.99 else Vector3.UP
	var right := reference.cross(forward).normalized()
	var up := forward.cross(right)
	return [right, up, forward]


## Create the MultiMeshInstance3D node for one batch over a
## baked atlas. `atlas` is the bake_impostor result
## dictionary (RenderingDevice texture RIDs) or
## {albedo: Texture2D, normal_depth: Texture2D} for imported
## atlases. The caller owns the node (add to scene, free
## with the atlas). Returns null on missing textures.
func create_batch_node(batch: Dictionary,
		atlas: Dictionary) -> MultiMeshInstance3D:
	var albedo := _as_texture(atlas, "albedo_texture", "albedo")
	var normal_depth := _as_texture(atlas,
			"normal_depth_texture", "normal_depth")
	if albedo == null or normal_depth == null:
		push_error("TorkImpostor: atlas textures missing")
		return null
	var instances: Array = batch.get("instances", [])
	var quad := QuadMesh.new()
	quad.size = Vector2.ONE
	var material := ShaderMaterial.new()
	material.shader = load(BILLBOARD_SHADER)
	material.set_shader_parameter("albedo_texture", albedo)
	material.set_shader_parameter("normal_depth_texture",
			normal_depth)
	if not instances.is_empty():
		material.set_shader_parameter("alpha_threshold",
				float(instances[0]["alpha_threshold"]))
	quad.material = material
	var multimesh := MultiMesh.new()
	multimesh.transform_format = MultiMesh.TRANSFORM_3D
	multimesh.use_colors = true
	multimesh.use_custom_data = true
	multimesh.mesh = quad
	multimesh.instance_count = instances.size()
	for i in instances.size():
		var instance: Dictionary = instances[i]
		var diameter := float(instance["radius_m"]) * 2.0
		var right: Vector3 = instance["right"]
		var up: Vector3 = instance["up"]
		# Toward-camera axis completes the billboard basis.
		var toward := right.cross(up).normalized()
		var basis := Basis(right * diameter, up * diameter,
				toward * diameter)
		multimesh.set_instance_transform(i,
				Transform3D(basis, instance["center"]))
		var tint: Color = instance["tint"]
		tint.a = float(instance["crossfade"])
		multimesh.set_instance_color(i, tint)
		var uv_rect: Vector4 = instance["uv_rect"]
		multimesh.set_instance_custom_data(i, Color(
				uv_rect.x, uv_rect.y, uv_rect.z, uv_rect.w))
	var node := MultiMeshInstance3D.new()
	node.name = "TorkImpostors_atlas%d" % int(
			batch.get("atlas_id", 0))
	node.multimesh = multimesh
	# Instances span the far field; per-instance culling is
	# the submission's job, so the node bounds cover the batch.
	node.custom_aabb = _batch_aabb(instances)
	return node


static func _as_texture(atlas: Dictionary, rid_key: String,
		texture_key: String) -> Texture2D:
	if atlas.has(texture_key) \
			and atlas[texture_key] is Texture2D:
		return atlas[texture_key]
	if atlas.has(rid_key):
		var rid: RID = atlas[rid_key]
		if rid.is_valid():
			var texture := Texture2DRD.new()
			texture.texture_rd_rid = rid
			return texture
	return null


static func _batch_aabb(instances: Array) -> AABB:
	if instances.is_empty():
		return AABB(Vector3.ZERO, Vector3.ONE)
	var bounds := AABB(instances[0]["center"], Vector3.ZERO)
	for instance in instances:
		var center: Vector3 = instance["center"]
		var r := float(instance["radius_m"])
		bounds = bounds.merge(AABB(center - Vector3.ONE * r,
				Vector3.ONE * r * 2.0))
	return bounds
