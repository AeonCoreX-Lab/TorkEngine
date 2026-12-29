@tool
extends RefCounted
## 3D viewport brush controller for the Tork Terrain dock.
##
## The editor plugin forwards `_forward_3d_gui_input` here when
## the dock's "3D brush" toggle is on and a terrain node exists
## in the edited scene. Picking is analytic ray-vs-heightfield
## (march + bisection against the model's bilinear height), so
## it needs no physics body, works before collision refreshes,
## and hits exactly the surface the sculptor sees — including
## on the Android editor, where the same code path takes touch
## press/drag. Only left mouse / touch are consumed, and only
## when the ray actually hits the terrain; right/middle drag
## (camera navigation), wheel and misses pass through to
## Godot's own viewport handling untouched. Layout stays
## Godot's — this only answers its input callback.
##
## A press begins a stroke, drag dabs are interpolated at
## quarter-radius spacing so fast drags stay continuous, and
## release ends the stroke: one drag is one undo step, the
## same contract as the 2D canvas. The preview ring is a
## terrain-draped line loop (64 segments following the
## heightfield) plus a centre marker, parented to the terrain
## node without an owner so it is never saved into the scene.

signal stroke_began(world_pos: Vector2)
signal dab_requested(world_pos: Vector2)
signal stroke_ended
signal hover_changed(hit: Variant) # Vector3 or null

const TorkTheme := preload(
    "res://addons/tork_editor/src/tork_theme.gd")
const RING_SEGMENTS := 64
const MAX_RAY_DISTANCE := 4000.0

var model: RefCounted
var terrain_node: Node3D
var brush_radius := 8.0
var enabled := false

var _pressing := false
var _last_dab := Vector2.ZERO
var _ring: MeshInstance3D
var _marker: MeshInstance3D


## Ray vs heightfield: march the ray in cell-sized steps until
## it goes below the surface, then bisect. Returns the hit
## Vector3, or null on a miss. Pure function of the model, so
## the headless harness asserts it without an editor.
static func ray_heightfield_intersect(p_model: RefCounted,
        origin: Vector3, direction: Vector3) -> Variant:
    if p_model == null or direction.length_squared() < 0.000001:
        return null
    var dir := direction.normalized()
    var step: float = maxf(p_model.cell_size * 0.5, 0.05)
    var prev_t := 0.0
    var prev_gap: float = origin.y - p_model.sample_height(
        origin.x, origin.z)
    if prev_gap <= 0.0:
        return origin
    var t := step
    while t <= MAX_RAY_DISTANCE:
        var point := origin + dir * t
        # Outside the terrain rect the height clamps to the
        # border; only count hits inside the rect (with a
        # half-cell margin) so edge-on rays past the terrain
        # do not phantom-hit the clamped border height.
        var extent: Vector2 = p_model.world_extent()
        var inside: bool = point.x >= p_model.origin.x - step \
            and point.z >= p_model.origin.y - step \
            and point.x <= p_model.origin.x + extent.x + step \
            and point.z <= p_model.origin.y + extent.y + step
        var gap: float = point.y - p_model.sample_height(
            point.x, point.z)
        if inside and gap <= 0.0:
            var lo := prev_t
            var hi := t
            for i in 24:
                var mid := (lo + hi) * 0.5
                var mid_point := origin + dir * mid
                if mid_point.y - p_model.sample_height(
                        mid_point.x, mid_point.z) > 0.0:
                    lo = mid
                else:
                    hi = mid
            var hit := origin + dir * hi
            hit.y = p_model.sample_height(hit.x, hit.z)
            return hit
        prev_t = t
        prev_gap = gap
        t += step
        # Ray climbing away above the terrain never hits.
        if dir.y > 0.0 and prev_gap > 0.0 and t > step * 4.0:
            return null
    return null


func pick(camera: Camera3D, screen_pos: Vector2) -> Variant:
    if camera == null or model == null:
        return null
    var origin := camera.project_ray_origin(screen_pos)
    var direction := camera.project_ray_normal(screen_pos)
    # Terrain node may be transformed in the scene; pick in
    # terrain-local space, report world-space hits.
    if terrain_node != null and is_instance_valid(terrain_node):
        var inverse := terrain_node.global_transform.affine_inverse()
        var local_hit: Variant = ray_heightfield_intersect(
            model, inverse * origin,
            (inverse.basis * direction).normalized())
        if local_hit == null:
            return null
        return terrain_node.global_transform * local_hit
    return ray_heightfield_intersect(model, origin, direction)


func is_pressing() -> bool:
    return _pressing


## Feed one viewport GUI event. Returns true when consumed
## (the plugin then returns AFTER_GUI_INPUT_STOP).
func handle_event(camera: Camera3D, event: InputEvent) -> bool:
    if not enabled or model == null:
        return false
    if event is InputEventMouseMotion:
        var hit: Variant = pick(camera, event.position)
        _update_preview(hit)
        hover_changed.emit(hit)
        if _pressing and hit != null:
            _dab_along(Vector2(hit.x, hit.z))
            return true
        return false
    if event is InputEventMouseButton:
        if event.button_index != MOUSE_BUTTON_LEFT:
            return false
        if event.pressed:
            return _begin(camera, event.position)
        if _pressing:
            _end()
            return true
        return false
    if event is InputEventScreenTouch:
        if event.pressed:
            return _begin(camera, event.position)
        if _pressing:
            _end()
            return true
        return false
    if event is InputEventScreenDrag:
        var hit: Variant = pick(camera, event.position)
        _update_preview(hit)
        hover_changed.emit(hit)
        if _pressing and hit != null:
            _dab_along(Vector2(hit.x, hit.z))
            return true
        return false
    return false


func _begin(camera: Camera3D, screen_pos: Vector2) -> bool:
    var hit: Variant = pick(camera, screen_pos)
    _update_preview(hit)
    hover_changed.emit(hit)
    if hit == null:
        return false
    _pressing = true
    _last_dab = Vector2(hit.x, hit.z)
    stroke_began.emit(_last_dab)
    dab_requested.emit(_last_dab)
    return true


func _end() -> void:
    _pressing = false
    stroke_ended.emit()


## Cancel an in-progress stroke (toggle off / node removed).
func cancel() -> void:
    if _pressing:
        _end()
    _clear_preview()


func _dab_along(world_pos: Vector2) -> void:
    var spacing := maxf(brush_radius * 0.25, 0.1)
    var distance := _last_dab.distance_to(world_pos)
    if distance < spacing:
        return
    var steps := int(distance / spacing)
    for i in range(1, steps + 1):
        var pos := _last_dab.lerp(
            world_pos, float(i) / float(steps))
        dab_requested.emit(pos)
    _last_dab = world_pos


func _ensure_preview() -> void:
    if terrain_node == null \
            or not is_instance_valid(terrain_node):
        return
    if _ring == null or not is_instance_valid(_ring):
        _ring = MeshInstance3D.new()
        _ring.name = "TorkBrushRing"
        var material := StandardMaterial3D.new()
        material.shading_mode = \
            BaseMaterial3D.SHADING_MODE_UNSHADED
        material.albedo_color = TorkTheme.ORANGE
        material.no_depth_test = true
        _ring.material_override = material
        terrain_node.add_child(_ring)
        # No owner: editor-only preview, never saved.
    if _marker == null or not is_instance_valid(_marker):
        _marker = MeshInstance3D.new()
        _marker.name = "TorkBrushCentre"
        var sphere := SphereMesh.new()
        sphere.radius = 0.18
        sphere.height = 0.36
        _marker.mesh = sphere
        var material := StandardMaterial3D.new()
        material.shading_mode = \
            BaseMaterial3D.SHADING_MODE_UNSHADED
        material.albedo_color = TorkTheme.ORANGE
        material.no_depth_test = true
        _marker.material_override = material
        terrain_node.add_child(_marker)


func _update_preview(hit: Variant) -> void:
    if hit == null or model == null:
        _clear_preview()
        return
    _ensure_preview()
    if _ring == null:
        return
    var centre := Vector3(hit)
    var local_centre := centre
    if terrain_node != null and is_instance_valid(terrain_node):
        local_centre = terrain_node.to_local(centre)
    var mesh := ImmediateMesh.new()
    mesh.surface_begin(Mesh.PRIMITIVE_LINE_STRIP)
    for i in RING_SEGMENTS + 1:
        var angle := TAU * float(i) / float(RING_SEGMENTS)
        var x := local_centre.x + cos(angle) * brush_radius
        var z := local_centre.z + sin(angle) * brush_radius
        var y: float = model.sample_height(x, z) + 0.08
        mesh.surface_add_vertex(Vector3(x, y, z))
    mesh.surface_end()
    _ring.mesh = mesh
    _ring.visible = true
    _marker.position = local_centre + Vector3(0, 0.1, 0)
    _marker.visible = true


func _clear_preview() -> void:
    if _ring != null and is_instance_valid(_ring):
        _ring.visible = false
    if _marker != null and is_instance_valid(_marker):
        _marker.visible = false


func preview_visible() -> bool:
    return _ring != null and is_instance_valid(_ring) \
        and _ring.visible
