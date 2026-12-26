extends CanvasLayer
## HUD for the playable slice (GDScript harness only): collectible
## counter, win banner, help line, and simple touch buttons that feed
## a direction into the player. Buttons work with mouse and touch.

signal touch_direction_changed(direction: Vector3)
signal touch_jump_changed(pressed: bool)

var _counter: Label
var _banner: Label
var _held: Dictionary = {}


func _init() -> void:
	name = "HUD"
	_counter = _make_label("Collected: 0 / 0", 28, Vector2(16, 12))
	add_child(_counter)

	_banner = _make_label("", 44, Vector2(0, 120))
	_banner.set_anchors_preset(Control.PRESET_CENTER_TOP)
	_banner.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_banner.grow_horizontal = Control.GROW_DIRECTION_BOTH
	add_child(_banner)

	var help := _make_label(
		"WASD / arrows: move    Space: jump    Collect every orb!", 18, Vector2(16, 52))
	add_child(help)

	# Touch D-pad, bottom-left; jump button bottom-right. Large targets
	# for phone play. Held state is tracked per direction so diagonals
	# from two fingers work.
	_add_touch_button("<", Vector3.LEFT, Vector2(16, -150), false)
	_add_touch_button(">", Vector3.RIGHT, Vector2(176, -150), false)
	_add_touch_button("^", Vector3.FORWARD, Vector2(96, -230), false)
	_add_touch_button("v", Vector3.BACK, Vector2(96, -80), false)
	_add_touch_button("JUMP", Vector3.ZERO, Vector2(-150, -150), true)


func _make_label(text: String, font_size: int, offset: Vector2) -> Label:
	var label := Label.new()
	label.text = text
	label.position = offset
	label.add_theme_font_size_override("font_size", font_size)
	label.add_theme_color_override("font_color", Color.WHITE)
	label.add_theme_color_override("font_shadow_color", Color(0, 0, 0, 0.8))
	label.add_theme_constant_override("shadow_offset_x", 2)
	label.add_theme_constant_override("shadow_offset_y", 2)
	return label


func _add_touch_button(text: String, direction: Vector3, offset: Vector2, is_jump: bool) -> void:
	var button := Button.new()
	button.text = text
	button.custom_minimum_size = Vector2(72, 64)
	button.modulate = Color(1, 1, 1, 0.75)
	if offset.x < 0.0:
		button.set_anchors_preset(Control.PRESET_BOTTOM_RIGHT)
		button.position = offset
	else:
		button.set_anchors_preset(Control.PRESET_BOTTOM_LEFT)
		button.position = offset
	button.button_down.connect(_on_button_down.bind(direction, is_jump))
	button.button_up.connect(_on_button_up.bind(direction, is_jump))
	add_child(button)


func _on_button_down(direction: Vector3, is_jump: bool) -> void:
	if is_jump:
		touch_jump_changed.emit(true)
	else:
		_held[direction] = true
		_emit_touch_direction()


func _on_button_up(direction: Vector3, is_jump: bool) -> void:
	if is_jump:
		touch_jump_changed.emit(false)
	else:
		_held.erase(direction)
		_emit_touch_direction()


func _emit_touch_direction() -> void:
	var direction := Vector3.ZERO
	for held_direction in _held.keys():
		direction += held_direction
	touch_direction_changed.emit(direction)


func set_counter(collected: int, total: int) -> void:
	_counter.text = "Collected: %d / %d" % [collected, total]


func show_win() -> void:
	_banner.text = "You win! All orbs collected."
