@tool
extends RefCounted
## Default dock layout for the Tork editor plugin.
##
## Phone evidence behind this layout: in the Android editor only
## the upper-left dock column was visible, so the docks placed
## bottom-left (Terrain, PCG) and on the right (Render, ECS,
## Sequencer) could not be found, while Modules/Hub
## (upper-left) were seen. All seven Tork docks therefore
## default to the upper-left slot as one tab strip, in the order
## below: the everyday docks first (Modules, Terrain, Render,
## Hub), then PCG, ECS, Sequencer. Tab names are short so the
## first tabs fit a phone-width dock without scrolling; the full
## "Tork ..." title stays in each dock's header. Renaming the
## tabs also drops saved per-project layouts keyed by the old
## long names, so existing projects get these defaults instead
## of staying pinned in the hidden slots. Users can still drag
## docks anywhere; Godot remembers their layout from then on.
##
## Slot values mirror EditorPlugin.DOCK_SLOT_LEFT_UL (0). This
## file stays pure logic so the headless harness can assert the
## layout without opening an editor window.

const SLOT_LEFT_UL := 0

## [tab name, dock script] in tab order.
const DOCKS := [
	["Modules", "res://addons/tork_editor/src/module_panel.gd"],
	["Terrain", "res://addons/tork_editor/src/terrain_dock.gd"],
	["Render",
		"res://addons/tork_editor/src/render_settings_dock.gd"],
	["Hub", "res://addons/tork_editor/src/hub_dock.gd"],
	["PCG", "res://addons/tork_editor/src/pcg_dock.gd"],
	["ECS", "res://addons/tork_editor/src/ecs_inspector.gd"],
	["Sequencer", "res://addons/tork_editor/src/sequencer_dock.gd"],
]


static func tab_names() -> Array:
	var names: Array = []
	for entry in DOCKS:
		names.append(entry[0])
	return names
