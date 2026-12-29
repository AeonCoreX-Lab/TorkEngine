extends SceneTree
## Screenshot pass for the Tork editor docks: renders every
## dock at desktop size (1280x900) and phone width (390x844,
## the Android editor case) with the Tork theme applied, and
## saves PNGs for visual inspection. Run via
## tests/run_screenshots.sh (Xvfb when no display); pass an
## output directory after `--`. This is a visual check aid,
## not a pixel-diff test: a human/agent looks at the shots.

const TorkTheme := preload(
    "res://addons/tork_editor/src/tork_theme.gd")

const DOCKS := {
    "modules": "res://addons/tork_editor/src/module_panel.gd",
    "ecs": "res://addons/tork_editor/src/ecs_inspector.gd",
    "pcg": "res://addons/tork_editor/src/pcg_dock.gd",
    "sequencer":
        "res://addons/tork_editor/src/sequencer_dock.gd",
    "hub": "res://addons/tork_editor/src/hub_dock.gd",
    "terrain": "res://addons/tork_editor/src/terrain_dock.gd",
    "render":
        "res://addons/tork_editor/src/render_settings_dock.gd",
}
const SIZES := {
    "desktop": Vector2i(1280, 900),
    "phone": Vector2i(390, 844),
}

var _out_dir := "/tmp/tork-editor-shots"
var _jobs: Array = []
var _current: Control
var _frame := 0
var _saved := 0


func _initialize() -> void:
    var args := OS.get_cmdline_user_args()
    if not args.is_empty():
        _out_dir = args[0]
    DirAccess.make_dir_recursive_absolute(_out_dir)
    for size_name in SIZES:
        for dock_name in DOCKS:
            _jobs.append([size_name, dock_name])
    _next_job()


func _next_job() -> void:
    if _current != null:
        root.remove_child(_current)
        _current.queue_free()
        _current = null
    if _jobs.is_empty():
        print("SCREENSHOTS: %d saved to %s" % [_saved, _out_dir])
        quit(0)
        return
    var job: Array = _jobs.pop_front()
    var size: Vector2i = SIZES[job[0]]
    DisplayServer.window_set_size(size)
    root.size = size
    var panel := PanelContainer.new()
    panel.set_anchors_preset(Control.PRESET_FULL_RECT)
    panel.theme = TorkTheme.build_theme()
    var dock: Control = load(DOCKS[job[1]]).new()
    panel.add_child(dock)
    root.add_child(panel)
    _current = panel
    _current.set_meta("shot_name",
        "%s-%s.png" % [job[1], job[0]])
    _frame = 0


func _process(_delta: float) -> bool:
    _frame += 1
    if _frame < 4:
        return false
    var image := root.get_texture().get_image()
    var path := _out_dir.path_join(
        String(_current.get_meta("shot_name")))
    var err := image.save_png(path)
    if err != OK:
        printerr("screenshot failed: ", path, " error ", err)
        quit(1)
        return true
    print("saved ", path, " ", image.get_size())
    _saved += 1
    _next_job()
    return false
