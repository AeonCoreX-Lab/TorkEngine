@tool
extends Control
## Top-down (XZ) plot of the PCG preview's final points, drawn
## under the graph canvas in the "Tork PCG" dock. Pure drawing:
## the dock feeds it points/bounds from pcg_preview.gd.

const TorkTheme := preload("res://addons/tork_editor/src/tork_theme.gd")

var points: Array = []  # Array[Vector2], world XZ
var bounds := Rect2()
var caption := "Run preview to plot points (top-down XZ)."


func set_result(new_points: Array, new_bounds: Rect2,
		new_caption: String) -> void:
	points = new_points
	bounds = new_bounds
	caption = new_caption
	queue_redraw()


func _draw() -> void:
	var rect := Rect2(Vector2.ZERO, size)
	draw_rect(rect, TorkTheme.NAVY_DARK)
	draw_rect(rect, TorkTheme.BORDER, false, 1.0)
	var font := get_theme_default_font()
	draw_string(font, Vector2(8, 16), caption,
		HORIZONTAL_ALIGNMENT_LEFT, size.x - 16, 12, TorkTheme.TEXT_MUTED)
	if points.is_empty():
		return
	var plot := Rect2(Vector2(10, 24),
		Vector2(maxf(size.x - 20, 1.0), maxf(size.y - 34, 1.0)))
	var span := Vector2(maxf(bounds.size.x, 0.001),
		maxf(bounds.size.y, 0.001))
	var scale_factor := minf(plot.size.x / span.x, plot.size.y / span.y)
	var origin := plot.position + (plot.size - span * scale_factor) * 0.5
	# Bounds outline, then points (capped draw for huge previews).
	draw_rect(Rect2(origin, span * scale_factor),
		TorkTheme.BORDER, false, 1.0)
	var draw_count := mini(points.size(), 4000)
	for i in draw_count:
		var p: Vector2 = points[i]
		var at := origin + (p - bounds.position) * scale_factor
		draw_circle(at, 2.0, TorkTheme.ORANGE)
	if points.size() > draw_count:
		draw_string(font, Vector2(8, size.y - 6),
			"showing %d of %d points" % [draw_count, points.size()],
			HORIZONTAL_ALIGNMENT_LEFT, size.x - 16, 11,
			TorkTheme.TEXT_MUTED)
