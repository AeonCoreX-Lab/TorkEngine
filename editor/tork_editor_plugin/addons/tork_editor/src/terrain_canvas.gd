@tool
extends Control
## Top-down terrain preview + brush input for the Tork Terrain
## dock. Draws the heightfield shaded by height with the
## dominant paint layer tinted in, the brush ring at the
## pointer, and grass-preview points when present. Mouse and
## touch both drive dabs (desktop + Android editor): press
## begins a stroke, drag dabs along the path (interpolated so
## fast drags do not leave gaps), release ends the stroke.
## The canvas owns no terrain state; the dock/model do.

signal stroke_began(world_pos: Vector2)
signal dab_requested(world_pos: Vector2)
signal stroke_ended
signal hover_changed(world_pos: Vector2)

const TorkTheme := preload(
    "res://addons/tork_editor/src/tork_theme.gd")
const LAYER_COLORS: Array[Color] = [
    Color("4a7c3a"), Color("7a5a38"), Color("6e7683"),
    Color("c2a15c"), Color("e8edf2"), Color("4c3a28"),
    Color("8a8d90"), Color("3a6b4f"),
]

var model: RefCounted
var brush_radius := 8.0
var grass_points: Array = []

var _hover := Vector2(-1, -1)
var _pressing := false
var _last_dab := Vector2.ZERO


func _init() -> void:
    custom_minimum_size = Vector2(260, 260)
    size_flags_horizontal = Control.SIZE_EXPAND_FILL
    mouse_filter = Control.MOUSE_FILTER_STOP
    clip_contents = true


func refresh() -> void:
    queue_redraw()


## Canvas rect the terrain maps into (square, centred, with a
## small margin so the brush ring is visible at the edges).
func map_rect() -> Rect2:
    var side := minf(size.x, size.y) - 16.0
    side = maxf(side, 32.0)
    return Rect2((size - Vector2(side, side)) * 0.5,
        Vector2(side, side))


func world_to_canvas(world: Vector2) -> Vector2:
    if model == null:
        return Vector2.ZERO
    var rect := map_rect()
    var extent: Vector2 = model.world_extent()
    var t := Vector2(
        (world.x - model.origin.x) / maxf(extent.x, 0.001),
        (world.y - model.origin.y) / maxf(extent.y, 0.001))
    return rect.position + t * rect.size


func canvas_to_world(pos: Vector2) -> Vector2:
    if model == null:
        return Vector2.ZERO
    var rect := map_rect()
    var t := (pos - rect.position) / rect.size
    t.x = clampf(t.x, 0.0, 1.0)
    t.y = clampf(t.y, 0.0, 1.0)
    return model.origin + t * model.world_extent()


func _brush_canvas_radius() -> float:
    if model == null:
        return 8.0
    var extent: Vector2 = model.world_extent()
    return brush_radius / maxf(extent.x, 0.001) * map_rect().size.x


func _draw() -> void:
    draw_rect(Rect2(Vector2.ZERO, size), TorkTheme.NAVY_DARK)
    if model == null:
        return
    var rect := map_rect()
    var stats: Dictionary = model.stats()
    var lo := float(stats["min_height"])
    var hi := float(stats["max_height"])
    var span := maxf(hi - lo, 0.001)
    # One rect per sample; grids are capped at 512 but the dock
    # default is 65x65, and step keeps huge grids drawable.
    var step := 1
    while model.width / step > 160 or model.depth / step > 160:
        step *= 2
    var cell := rect.size / Vector2(
        float(model.width - 1), float(model.depth - 1))
    for z in range(0, model.depth, step):
        for x in range(0, model.width, step):
            var h: float = model.height_at(x, z)
            var shade: float = 0.55 + 0.45 * (h - lo) / span
            var base: Color = LAYER_COLORS[
                model.dominant_layer(x, z) % LAYER_COLORS.size()]
            var color := Color(base.r * shade, base.g * shade,
                base.b * shade)
            var pos := rect.position + Vector2(x, z) * cell
            draw_rect(Rect2(pos, cell * float(step) + Vector2.ONE),
                color)
    draw_rect(rect, TorkTheme.BORDER, false, 1.0)
    for point in grass_points:
        var p: Vector3 = point
        draw_circle(world_to_canvas(Vector2(p.x, p.z)), 1.6,
            Color("9fe870"))
    if _hover.x >= 0.0:
        var centre := world_to_canvas(_hover)
        draw_arc(centre, _brush_canvas_radius(), 0.0, TAU, 48,
            TorkTheme.ORANGE, 2.0)
        draw_circle(centre, 2.5, TorkTheme.ORANGE)


func _begin_at(pos: Vector2) -> void:
    _pressing = true
    _hover = canvas_to_world(pos)
    _last_dab = _hover
    stroke_began.emit(_hover)
    dab_requested.emit(_hover)
    queue_redraw()


func _drag_to(pos: Vector2) -> void:
    _hover = canvas_to_world(pos)
    hover_changed.emit(_hover)
    if _pressing:
        # Interpolate dabs every quarter radius so a fast
        # stroke stays continuous on mouse and touch alike.
        var spacing := maxf(brush_radius * 0.25, 0.05)
        var distance := _last_dab.distance_to(_hover)
        var steps := int(distance / spacing)
        for i in range(1, steps + 1):
            var at := _last_dab.lerp(_hover,
                float(i) / float(maxi(steps, 1)))
            dab_requested.emit(at)
        if steps > 0:
            _last_dab = _hover
    queue_redraw()


func _end_stroke() -> void:
    if not _pressing:
        return
    _pressing = false
    stroke_ended.emit()
    queue_redraw()


func _gui_input(event: InputEvent) -> void:
    if event is InputEventMouseButton:
        var button := event as InputEventMouseButton
        if button.button_index == MOUSE_BUTTON_LEFT:
            if button.pressed:
                _begin_at(button.position)
            else:
                _end_stroke()
            accept_event()
    elif event is InputEventMouseMotion:
        _drag_to((event as InputEventMouseMotion).position)
    elif event is InputEventScreenTouch:
        var touch := event as InputEventScreenTouch
        if touch.pressed:
            _begin_at(touch.position)
        else:
            _end_stroke()
        accept_event()
    elif event is InputEventScreenDrag:
        _drag_to((event as InputEventScreenDrag).position)
        accept_event()
