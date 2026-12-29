@tool
extends ScrollContainer
## Host wrapper for one Tork editor dock.
##
## Why this exists (root cause of the 2026-12-29 phone bug:
## thousands of RenderingDevice errors -- draw_list inactive,
## framebuffer/named_texture null, pipeline mismatch -- as soon
## as the 2D view opened): the docks are VBoxContainers whose
## stacked autowrap Labels report a minimum width of ~1px, so
## their minimum height is computed at ~1px width and explodes
## (measured in the editor: Tork Render min height 14602px,
## Tork Modules 10138px, Tork Sequencer 9834px). Added straight
## to a dock slot, that minimum size squeezes the editor's
## central viewport until its render target request exceeds the
## GPU's maximum texture dimension (8192 on the phone); texture
## creation fails and every redraw cascades into the error spam.
##
## The host fixes it structurally: a ScrollContainer's minimum
## size does not propagate its content's minimum height, so the
## dock slot and central viewport stay sane whatever the dock
## content demands. mount() additionally bounds stacked
## autowrap labels to a sane minimum width so the dock's own
## minimum height stays in the hundreds of pixels, not tens of
## thousands.
##
## The host also carries the lazy-startup placeholder: the
## plugin adds seven hosts immediately (cheap, so the editor
## presents its first frame fast) and mounts each real dock
## one per frame, updating the placeholder progress text.

const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

## Minimum width given to stacked autowrap labels. Wide enough
## that their wrapped height stays small, narrow enough for a
## phone-width dock.
const LABEL_MIN_WIDTH := 180.0

var _placeholder: VBoxContainer
var _progress: Label
var _mounted: Control


func _init(dock_name: String = "Tork") -> void:
	name = dock_name
	horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	vertical_scroll_mode = ScrollContainer.SCROLL_MODE_AUTO
	_placeholder = VBoxContainer.new()
	_placeholder.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_placeholder.add_theme_constant_override("separation", 6)
	_placeholder.add_child(TorkTheme.build_header(dock_name))
	_progress = Label.new()
	_progress.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_progress.custom_minimum_size.x = LABEL_MIN_WIDTH
	_progress.add_theme_color_override("font_color",
		TorkTheme.TEXT_MUTED)
	_progress.text = "Loading %s..." % dock_name
	_placeholder.add_child(_progress)
	add_child(_placeholder)


## Placeholder progress/feedback while the real dock is still
## queued in the plugin's lazy build sequence.
func set_progress(text: String) -> void:
	if _progress != null:
		_progress.text = text


func is_mounted() -> bool:
	return _mounted != null


## Replace the placeholder with the built dock control.
func mount(dock: Control) -> void:
	if _placeholder != null:
		remove_child(_placeholder)
		_placeholder.queue_free()
		_placeholder = null
		_progress = null
	_mounted = dock
	dock.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	dock.size_flags_vertical = Control.SIZE_EXPAND_FILL
	# add_child runs the dock's _ready() (which builds its UI)
	# when the host is inside the tree; bound labels after it.
	add_child(dock)
	bound_autowrap_labels(dock)


## Give every stacked (VBox child) autowrap Label a sane
## minimum width. Labels in HBox rows keep their authored
## widths: they do not propagate height to the dock, and
## widening them could overflow a phone-width dock. Labels
## created later inside an inner ScrollContainer (module
## rows) are not walked, but their height cannot propagate
## past that scroll container either.
static func bound_autowrap_labels(node: Node) -> void:
	if node is Label:
		var label := node as Label
		if label.autowrap_mode != TextServer.AUTOWRAP_OFF \
				and label.get_parent() is VBoxContainer \
				and label.custom_minimum_size.x < LABEL_MIN_WIDTH:
			label.custom_minimum_size.x = LABEL_MIN_WIDTH
	for child in node.get_children():
		bound_autowrap_labels(child)
