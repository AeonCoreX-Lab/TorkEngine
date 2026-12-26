@tool
extends RefCounted
## TorkEngine editor theme: dark navy surfaces with the orange
## torque-arc accent, taken from branding/logo.svg
## (navy #0B1D3A, orange #FF7A1A, white).
##
## Scope, honestly: a Godot editor plugin cannot retheme the whole
## editor through a supported API. The plugin applies this theme to
## its own docks by default. Setting the project setting
## tork/editor/apply_theme_to_editor = true additionally assigns it
## to the editor base control (restored when the plugin exits);
## that is a blunt override of the user's editor theme and is off
## by default. One renderer note: this is editor UI styling only,
## it does not touch the game's rendering.

const NAVY := Color("0b1d3a")
const NAVY_DARK := Color("071426")
const NAVY_PANEL := Color("10233f")
const NAVY_RAISED := Color("173052")
const ORANGE := Color("ff7a1a")
const ORANGE_DIM := Color("c75e12")
const TEXT := Color("f2f5fa")
const TEXT_MUTED := Color("9fb2cc")
const BORDER := Color("27436e")

const LOGO_PATH := "res://addons/tork_editor/icons/tork_logo.svg"


static func _style(bg: Color, border: Color = BORDER, radius: int = 4) -> StyleBoxFlat:
	var s := StyleBoxFlat.new()
	s.bg_color = bg
	s.border_color = border
	s.set_border_width_all(1)
	s.set_corner_radius_all(radius)
	s.set_content_margin_all(6.0)
	return s


static func build_theme() -> Theme:
	var theme := Theme.new()

	theme.set_stylebox("panel", "Panel", _style(NAVY_DARK, NAVY_DARK, 0))
	theme.set_stylebox("panel", "PanelContainer", _style(NAVY, BORDER))
	theme.set_color("font_color", "Label", TEXT)
	theme.set_color("font_shadow_color", "Label", Color(0, 0, 0, 0))

	theme.set_stylebox("normal", "Button", _style(NAVY_RAISED))
	theme.set_stylebox("hover", "Button", _style(NAVY_RAISED.lightened(0.12), ORANGE_DIM))
	theme.set_stylebox("pressed", "Button", _style(ORANGE_DIM, ORANGE))
	theme.set_stylebox("disabled", "Button", _style(NAVY_PANEL, BORDER))
	theme.set_stylebox("focus", "Button", _style(Color(0, 0, 0, 0), ORANGE))
	theme.set_color("font_color", "Button", TEXT)
	theme.set_color("font_hover_color", "Button", TEXT)
	theme.set_color("font_pressed_color", "Button", Color.WHITE)
	theme.set_color("font_disabled_color", "Button", TEXT_MUTED)
	theme.set_color("font_focus_color", "Button", TEXT)

	# CheckBox is a Button subclass; tint its text and let the
	# editor's own check icons show (plugin ships no icon font).
	theme.set_color("font_color", "CheckBox", TEXT)
	theme.set_color("font_disabled_color", "CheckBox", TEXT_MUTED)
	theme.set_color("font_hover_color", "CheckBox", TEXT)
	theme.set_color("font_pressed_color", "CheckBox", TEXT)
	theme.set_stylebox("normal", "CheckBox", _style(NAVY_PANEL, BORDER))
	theme.set_stylebox("hover", "CheckBox",
		_style(NAVY_RAISED, ORANGE_DIM))
	theme.set_stylebox("pressed", "CheckBox", _style(NAVY_RAISED, ORANGE))
	theme.set_stylebox("disabled", "CheckBox", _style(NAVY_PANEL, BORDER))
	theme.set_stylebox("focus", "CheckBox", _style(Color(0, 0, 0, 0), ORANGE))

	theme.set_stylebox("normal", "LineEdit", _style(NAVY_DARK))
	theme.set_stylebox("focus", "LineEdit", _style(NAVY_DARK, ORANGE))
	theme.set_color("font_color", "LineEdit", TEXT)
	theme.set_color("font_placeholder_color", "LineEdit", TEXT_MUTED)
	theme.set_color("caret_color", "LineEdit", ORANGE)
	theme.set_color("selection_color", "LineEdit", ORANGE_DIM)

	theme.set_stylebox("panel", "Tree", _style(NAVY_DARK, BORDER))
	theme.set_color("font_color", "Tree", TEXT)
	theme.set_color("font_selected_color", "Tree", Color.WHITE)
	theme.set_color("guide_color", "Tree", BORDER)
	theme.set_stylebox("selected", "Tree", _style(NAVY_RAISED, NAVY_RAISED, 2))
	theme.set_stylebox("cursor", "Tree", _style(Color(0, 0, 0, 0), ORANGE, 2))

	theme.set_stylebox("tab_selected", "TabContainer", _style(NAVY_PANEL, ORANGE))
	theme.set_stylebox("tab_unselected", "TabContainer", _style(NAVY_DARK, BORDER))
	theme.set_stylebox("panel", "TabContainer", _style(NAVY, BORDER))
	theme.set_color("font_selected_color", "TabContainer", TEXT)
	theme.set_color("font_unselected_color", "TabContainer", TEXT_MUTED)

	theme.set_stylebox("separator", "HSeparator", _style(BORDER, BORDER, 0))
	theme.set_stylebox("separator", "VSeparator", _style(BORDER, BORDER, 0))
	theme.set_color("font_color", "RichTextLabel", TEXT)
	theme.set_stylebox("normal", "RichTextLabel", _style(NAVY_DARK, BORDER))
	theme.set_stylebox("focus", "RichTextLabel", _style(NAVY_DARK, ORANGE))

	# Graph canvas (PCG dock) and timeline-adjacent controls.
	theme.set_stylebox("panel", "GraphEdit", _style(NAVY_DARK, BORDER, 0))
	theme.set_color("grid_major", "GraphEdit", BORDER)
	theme.set_color("grid_minor", "GraphEdit", NAVY_PANEL)
	theme.set_color("activity", "GraphEdit", ORANGE)
	theme.set_stylebox("panel", "GraphNode", _style(NAVY_PANEL, BORDER, 6))
	theme.set_stylebox("panel_selected", "GraphNode",
		_style(NAVY_RAISED, ORANGE, 6))
	theme.set_stylebox("titlebar", "GraphNode",
		_style(NAVY_RAISED, NAVY_RAISED, 6))
	theme.set_stylebox("titlebar_selected", "GraphNode",
		_style(ORANGE_DIM, ORANGE, 6))
	theme.set_color("title_color", "GraphNode", TEXT)
	theme.set_stylebox("panel", "ItemList", _style(NAVY_DARK, BORDER))
	theme.set_color("font_color", "ItemList", TEXT)
	theme.set_stylebox("normal", "OptionButton", _style(NAVY_RAISED))
	theme.set_stylebox("hover", "OptionButton",
		_style(NAVY_RAISED.lightened(0.12), ORANGE_DIM))
	theme.set_color("font_color", "OptionButton", TEXT)
	theme.set_stylebox("normal", "SpinBox", _style(NAVY_DARK))
	theme.set_color("font_color", "SpinBox", TEXT)
	theme.set_stylebox("slider", "HSlider", _style(NAVY_PANEL, BORDER, 2))
	theme.set_stylebox("grabber_area", "HSlider", _style(ORANGE_DIM, ORANGE, 2))
	theme.set_stylebox("grabber_area_highlight", "HSlider",
		_style(ORANGE, ORANGE, 2))

	return theme


## Header row used at the top of both docks: logo (if it imported)
## plus a title. Returns a Control; never fails if the logo is
## missing, it just shows the title text.
static func build_header(title: String) -> Control:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	if ResourceLoader.exists(LOGO_PATH):
		var logo := TextureRect.new()
		logo.texture = load(LOGO_PATH) as Texture2D
		logo.custom_minimum_size = Vector2(28, 28)
		logo.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		logo.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		row.add_child(logo)
	var label := Label.new()
	label.text = title
	label.add_theme_font_size_override("font_size", 15)
	label.add_theme_color_override("font_color", ORANGE)
	label.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	row.add_child(label)
	return row
