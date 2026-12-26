extends Node3D
## FSR compositor example harness: quality-mode keys, a dynamic
## resolution controller mirroring modules/tork_upscale (canonical
## logic is the Rust crate; this is the throwaway GDScript mirror),
## and a HUD. Keys 1-5 select Native AA / Quality / Balanced /
## Performance / Ultra Performance, D toggles dynamic resolution.

const MODES := [
	["native_aa", 1.0],
	["quality", 1.0 / 1.5],
	["balanced", 1.0 / 1.7],
	["performance", 0.5],
	["ultra_performance", 1.0 / 3.0],
]

# DRS tuning: same defaults as tork_upscale::DrsConfig.
const TARGET_FRAME_MS := 1000.0 / 60.0
const MIN_SCALE := 1.0 / 3.0
const MAX_SCALE := 1.0
const HYSTERESIS := 0.05
const MAX_STEP := 0.05
const COOLDOWN_FRAMES := 30
const EMA_ALPHA := 0.1

var _mode_index := 1 # Quality
var _drs_enabled := false
var _scale: float = MODES[1][1]
var _ema_frame_ms := -1.0
var _cooldown := 0

@onready var _cube: MeshInstance3D = $Cube
@onready var _hud: Label = $HUD/Label


func _ready() -> void:
	var viewport := get_viewport()
	# Temporal upscale stage: Godot's built-in FSR2 (2.2) until the
	# FSR 3.1 SDK dispatch lands. The compositor pass runs before
	# it at internal resolution. XeSS is never a default and is
	# not offered here.
	viewport.scaling_3d_mode = Viewport.SCALING_3D_MODE_FSR2
	viewport.fsr_sharpness = 0.2
	_apply_scale(_scale)


func _apply_scale(scale: float) -> void:
	_scale = clampf(scale, MIN_SCALE, MAX_SCALE)
	get_viewport().scaling_3d_scale = _scale


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo:
		match event.keycode:
			KEY_1, KEY_2, KEY_3, KEY_4, KEY_5:
				_mode_index = event.keycode - KEY_1
				_cooldown = COOLDOWN_FRAMES
				_apply_scale(MODES[_mode_index][1])
			KEY_D:
				_drs_enabled = not _drs_enabled


func _process(delta: float) -> void:
	_cube.rotate_y(delta * 0.9)
	_cube.rotate_x(delta * 0.35)
	if _drs_enabled:
		_drs_update(delta * 1000.0)
	var viewport := get_viewport()
	var target := viewport.get_visible_rect().size
	var internal := target * viewport.scaling_3d_scale
	_hud.text = "mode %s  scale %.3f  internal %dx%d -> %dx%d  frame %.2f ms  DRS %s\nkeys 1-5 quality mode, D dynamic resolution" % [
		MODES[_mode_index][0], viewport.scaling_3d_scale,
		int(internal.x), int(internal.y), int(target.x), int(target.y),
		delta * 1000.0, "on" if _drs_enabled else "off",
	]


## Mirror of tork_upscale::DynamicResolution::update.
func _drs_update(frame_ms: float) -> void:
	if frame_ms <= 0.0 or is_nan(frame_ms) or is_inf(frame_ms):
		return
	_ema_frame_ms = frame_ms if _ema_frame_ms < 0.0 \
			else _ema_frame_ms + EMA_ALPHA * (frame_ms - _ema_frame_ms)
	if _cooldown > 0:
		_cooldown -= 1
		return
	var over := _ema_frame_ms > TARGET_FRAME_MS * (1.0 + HYSTERESIS)
	var under := _ema_frame_ms < TARGET_FRAME_MS * (1.0 - HYSTERESIS)
	if not over and not under:
		return
	var desired := _scale * sqrt(TARGET_FRAME_MS / _ema_frame_ms)
	var stepped := _scale + clampf(desired - _scale, -MAX_STEP, MAX_STEP)
	var new_scale := clampf(stepped, MIN_SCALE, MAX_SCALE)
	if absf(new_scale - _scale) < 0.000001:
		return
	_cooldown = COOLDOWN_FRAMES
	_apply_scale(new_scale)
