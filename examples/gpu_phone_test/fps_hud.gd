extends CanvasLayer
## FPS / frame-time HUD for the phone GPU test. Shows live FPS,
## average and worst frame time over a rolling window, the active
## GPU passes, and touch buttons that steer the player.

signal move_input(direction: Vector2)
signal jump_pressed
signal tier_pressed
signal pass_pressed

var _label: Label
var _frames: Array[float] = []
var _held: Dictionary = {}
var _tier_name := "mobile"
var _tier_button: Button
var _label_frame := 0


func _ready() -> void:
	_label = Label.new()
	_label.position = Vector2(16, 12)
	_label.add_theme_font_size_override("font_size", 28)
	_label.add_theme_color_override("font_color", Color.WHITE)
	_label.add_theme_color_override("font_shadow_color", Color(0, 0, 0, 0.8))
	_label.add_theme_constant_override("shadow_offset_x", 2)
	_label.add_theme_constant_override("shadow_offset_y", 2)
	add_child(_label)
	_make_button("<", Vector2(24, 560), Vector2(-1, 0))
	_make_button(">", Vector2(140, 560), Vector2(1, 0))
	_make_button("^", Vector2(82, 452), Vector2(0, -1))
	_make_button("v", Vector2(82, 668), Vector2(0, 1))
	var jump := Button.new()
	jump.text = "JUMP"
	jump.position = Vector2(1080, 580)
	jump.size = Vector2(170, 110)
	jump.add_theme_font_size_override("font_size", 32)
	jump.pressed.connect(func() -> void: jump_pressed.emit())
	add_child(jump)
	var tier := Button.new()
	_tier_button = tier
	tier.text = "TIER: mobile"
	tier.position = Vector2(1080, 12)
	tier.size = Vector2(170, 80)
	tier.add_theme_font_size_override("font_size", 24)
	tier.pressed.connect(func() -> void: tier_pressed.emit())
	add_child(tier)
	var pass_btn := Button.new()
	pass_btn.text = "PASS COST"
	pass_btn.position = Vector2(880, 12)
	pass_btn.size = Vector2(190, 80)
	pass_btn.add_theme_font_size_override("font_size", 28)
	pass_btn.pressed.connect(func() -> void: pass_pressed.emit())
	add_child(pass_btn)


func _make_button(text: String, pos: Vector2, dir: Vector2) -> void:
	var button := Button.new()
	button.text = text
	button.position = pos
	button.size = Vector2(100, 100)
	button.add_theme_font_size_override("font_size", 40)
	button.button_down.connect(func() -> void: _held[dir] = true)
	button.button_up.connect(func() -> void: _held.erase(dir))
	add_child(button)


func _process(delta: float) -> void:
	_frames.append(delta)
	if _frames.size() > 120:
		_frames.pop_front()
	var dir := Vector2.ZERO
	for key in _held:
		dir += key
	move_input.emit(dir.normalized() if dir != Vector2.ZERO else Vector2.ZERO)
	var avg := 0.0
	var worst := 0.0
	for f in _frames:
		avg += f
		worst = maxf(worst, f)
	avg /= maxf(1.0, float(_frames.size()))
	_label_frame += 1
	if _label_frame % 6 != 0:
		return # string building every frame is CPU waste on phone
	_label.text = "FPS %d  avg %.1f ms  worst %.1f ms\nRenderer: %s  Tier: %s - TIER cycles, PASS COST probes" % [
		Engine.get_frames_per_second(), avg * 1000.0, worst * 1000.0,
		RenderingServer.get_current_rendering_method(), _tier_name]

func set_tier(tier_name: String) -> void:
	_tier_name = tier_name
	if _tier_button != null:
		_tier_button.text = "TIER: " + tier_name
