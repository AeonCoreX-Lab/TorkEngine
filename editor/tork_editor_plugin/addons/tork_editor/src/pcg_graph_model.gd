@tool
extends RefCounted
## Pure-logic model for the "Tork PCG" dock: the graph behind the
## node canvas, over a tork_pcg graph JSON document. No UI in
## this file, so the
## headless harness can exercise every operation directly.
##
## The JSON schema mirrors the Rust types in
## modules/tork_pcg/src/nodes.rs (NodeKind variants + fields) and
## graph.rs (inputs in connection order, cycles buildable but
## rejected at evaluation). Honest limit: tork_pcg itself has no
## serialisation yet (see its README), so this JSON is the editor
## interchange format a future Rust loader must read; field names
## and arity/type rules are kept identical to the Rust side so
## that loader is mechanical.
##
## Schema (version 1):
##   {"version": 1, "kind": "tork_pcg_graph", "nodes": [
##     {"id": 0, "kind": "NoiseField", "params": {...}, "inputs": [],
##      "position": [40, 40]},
##     {"id": 1, "kind": "Scatter", "params": {...}, "inputs": [0]}]}
## "position" is editor-only canvas layout (optional; auto-layout
## fills it in when absent). A Rust loader ignores it.
## Node ids are stable editor ids (removing a node does not
## renumber the rest); a Rust loader maps them to insertion order.

const SCHEMA_VERSION := 1
const SCHEMA_KIND := "tork_pcg_graph"

## kind -> {output, min_inputs, max_inputs (-1 = unbounded),
## input_types (per slot, last repeats), defaults}
## Arity/type rules follow evaluate_node in nodes.rs, including
## Scatter's optional field input (0 or 1) and Filter's optional
## second Field input.
const NODE_KINDS := {
	"NoiseField": {
		"output": "Field", "min_inputs": 0, "max_inputs": 0,
		"input_types": [],
		"defaults": {"seed": 1, "width": 64, "depth": 64, "cell": 1.0,
			"origin": [0.0, 0.0], "feature_size": 24.0, "amplitude": 8.0,
			"base_height": 0.0, "octaves": 4},
	},
	"MaskThreshold": {
		"output": "Field", "min_inputs": 1, "max_inputs": 1,
		"input_types": ["Field"],
		"defaults": {"threshold": 2.0, "keep_above": true},
	},
	"Scatter": {
		"output": "Points", "min_inputs": 0, "max_inputs": 1,
		"input_types": ["Field"],
		"defaults": {"seed": 1, "count": 200,
			"area": {"min": [-32.0, -32.0], "max": [32.0, 32.0]},
			"min_distance": 0.0},
	},
	"SplinePath": {
		"output": "Points", "min_inputs": 0, "max_inputs": 0,
		"input_types": [],
		"defaults": {"control_points": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0],
			[20.0, 0.0, 10.0]], "spacing": 2.0, "include_end": true},
	},
	"Filter": {
		"output": "Points", "min_inputs": 1, "max_inputs": 2,
		"input_types": ["Points", "Field"],
		"defaults": {"min_height": -1000.0, "max_height": 1000.0,
			"max_slope_deg": 45.0},
	},
	"Jitter": {
		"output": "Points", "min_inputs": 1, "max_inputs": 1,
		"input_types": ["Points"],
		"defaults": {"seed": 1, "position_amount": 0.5,
			"yaw_amount": 0.5, "scale_range": [0.8, 1.2]},
	},
	"Merge": {
		"output": "Points", "min_inputs": 1, "max_inputs": -1,
		"input_types": ["Points"],
		"defaults": {},
	},
}

var nodes: Array = []  # [{id, kind, params, inputs, position:[x,y]}]
var _next_id := 0


static func kind_names() -> Array:
	var names := NODE_KINDS.keys()
	names.sort()
	return names


func node_by_id(id: int) -> Dictionary:
	for node in nodes:
		if int(node["id"]) == id:
			return node
	return {}


func node_count() -> int:
	return nodes.size()


## Add a node with the Rust-mirroring default params.
## Returns the new id, or -1 for an unknown kind.
func add_node(kind: String, params: Dictionary = {},
		position: Array = []) -> int:
	if not NODE_KINDS.has(kind):
		return -1
	var merged: Dictionary = NODE_KINDS[kind]["defaults"].duplicate(true)
	for key in params:
		merged[key] = params[key]
	var id := _next_id
	_next_id += 1
	var pos := position.duplicate() if position.size() == 2 \
		else [40.0 + 36.0 * float(nodes.size() % 5),
			40.0 + 110.0 * float(nodes.size() / 5)]
	nodes.append({"id": id, "kind": kind, "params": merged,
		"inputs": [], "position": pos})
	return id


## Canvas layout: store a node's editor position (JSON-safe).
func set_node_position(id: int, x: float, y: float) -> bool:
	var node := node_by_id(id)
	if node.is_empty():
		return false
	node["position"] = [x, y]
	return true


func node_position(id: int) -> Vector2:
	var node := node_by_id(id)
	var pos: Array = node.get("position", []) if not node.is_empty() else []
	if pos.size() == 2:
		return Vector2(float(pos[0]), float(pos[1]))
	return Vector2(40, 40)


## Edit one scalar/array param in place (canvas inspector).
## Returns "" or an error message.
func set_param(id: int, key: String, value: Variant) -> String:
	var node := node_by_id(id)
	if node.is_empty():
		return "unknown node %d" % id
	if not NODE_KINDS[node["kind"]]["defaults"].has(key):
		return "node %d (%s) has no param '%s'" % [id, node["kind"], key]
	node["params"][key] = value
	return ""


## Duplicate a node (params copied, edges not copied, offset on
## the canvas). Returns the new id or -1.
func duplicate_node(id: int) -> int:
	var node := node_by_id(id)
	if node.is_empty():
		return -1
	var pos := node_position(id) + Vector2(36, 36)
	return add_node(str(node["kind"]),
		node["params"].duplicate(true), [pos.x, pos.y])


## Left-to-right layout by longest-path depth from the sources,
## for imported graphs without positions and the dock's
## "Auto-layout" button. Cycles fall back to id order columns.
func auto_layout() -> void:
	var depth := {}
	for node in nodes:
		depth[int(node["id"])] = 0
	# Relax longest paths; bounded passes keep cycles finite.
	for _pass in maxi(nodes.size(), 1):
		var changed := false
		for node in nodes:
			for up in node["inputs"]:
				if depth.has(int(up)) \
						and depth[int(node["id"])] < depth[int(up)] + 1:
					depth[int(node["id"])] = depth[int(up)] + 1
					changed = true
		if not changed:
			break
	var row_in_column := {}
	var sorted := nodes.duplicate()
	sorted.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		return int(a["id"]) < int(b["id"]))
	for node in sorted:
		var column := int(depth[int(node["id"])])
		var row := int(row_in_column.get(column, 0))
		row_in_column[column] = row + 1
		node["position"] = [40.0 + 230.0 * column, 76.0 + 150.0 * row]


## Remove a node and every edge touching it. False if unknown.
func remove_node(id: int) -> bool:
	var found := false
	var kept: Array = []
	for node in nodes:
		if int(node["id"]) == id:
			found = true
			continue
		node["inputs"] = node["inputs"].filter(
			func(up: Variant) -> bool: return int(up) != id)
		kept.append(node)
	nodes = kept
	return found


## Connect `from_id`'s output into `to_id`'s next input slot,
## like Graph::connect in Rust. Cycles are allowed to be built
## (editor UX) and reported by validate(), matching Rust.
## Returns "" on success, else an error message.
func connect_nodes(from_id: int, to_id: int) -> String:
	if node_by_id(from_id).is_empty():
		return "unknown node %d" % from_id
	var to_node := node_by_id(to_id)
	if to_node.is_empty():
		return "unknown node %d" % to_id
	if from_id == to_id:
		return "node %d cannot connect to itself" % from_id
	if to_node["inputs"].has(from_id):
		return "node %d is already an input of node %d" % [from_id, to_id]
	var max_inputs := int(NODE_KINDS[to_node["kind"]]["max_inputs"])
	if max_inputs >= 0 and to_node["inputs"].size() >= max_inputs:
		return "node %d (%s) takes at most %d input(s)" % [
			to_id, to_node["kind"], max_inputs]
	to_node["inputs"].append(from_id)
	return ""


func disconnect_nodes(from_id: int, to_id: int) -> bool:
	var to_node := node_by_id(to_id)
	if to_node.is_empty() or not to_node["inputs"].has(from_id):
		return false
	to_node["inputs"].erase(from_id)
	return true


## Topological order (Kahn, smallest ready id first), mirroring
## Graph::topological_order. Returns {ok, order, cycle_nodes}.
func topological_order() -> Dictionary:
	var indegree := {}
	var dependents := {}
	for node in nodes:
		indegree[int(node["id"])] = 0
		dependents[int(node["id"])] = []
	for node in nodes:
		var seen: Array = []
		for up in node["inputs"]:
			if seen.has(int(up)) or not indegree.has(int(up)):
				continue
			seen.append(int(up))
			indegree[int(node["id"])] += 1
			dependents[int(up)].append(int(node["id"]))
	var ready: Array = []
	for id in indegree:
		if indegree[id] == 0:
			ready.append(id)
	ready.sort()
	var order: Array = []
	while not ready.is_empty():
		var id: int = ready.pop_front()
		order.append(id)
		for dep in dependents[id]:
			indegree[dep] -= 1
			if indegree[dep] == 0:
				ready.append(dep)
		ready.sort()
	var stuck: Array = []
	for id in indegree:
		if indegree[id] > 0:
			stuck.append(id)
	stuck.sort()
	return {"ok": stuck.is_empty(), "order": order, "cycle_nodes": stuck}


## Full validation: unknown kinds/inputs, arity, input types and
## cycles. Returns {ok, errors: [String], cycle_nodes, order}.
func validate() -> Dictionary:
	var errors: Array = []
	for node in nodes:
		var id := int(node["id"])
		var kind := str(node["kind"])
		if not NODE_KINDS.has(kind):
			errors.append("node %d: unknown kind '%s'" % [id, kind])
			continue
		var spec: Dictionary = NODE_KINDS[kind]
		var inputs: Array = node["inputs"]
		if inputs.size() < int(spec["min_inputs"]):
			errors.append("node %d (%s) needs %d input(s), got %d" % [
				id, kind, int(spec["min_inputs"]), inputs.size()])
		if int(spec["max_inputs"]) >= 0 and inputs.size() > int(spec["max_inputs"]):
			errors.append("node %d (%s) takes at most %d input(s), got %d" % [
				id, kind, int(spec["max_inputs"]), inputs.size()])
		for slot in inputs.size():
			var up := node_by_id(int(inputs[slot]))
			if up.is_empty():
				errors.append("node %d: input %d is unknown node %d" % [
					id, slot, int(inputs[slot])])
				continue
			var types: Array = spec["input_types"]
			if types.is_empty():
				continue
			var expected := str(types[mini(slot, types.size() - 1)])
			var got := str(NODE_KINDS.get(str(up["kind"]), {}).get("output", "?"))
			if got != expected:
				errors.append("node %d (%s) input %d expects %s, node %d (%s) gives %s" % [
					id, kind, slot, expected, int(up["id"]), up["kind"], got])
	var topo := topological_order()
	if not topo["ok"]:
		errors.append("graph contains a cycle involving nodes %s" % str(topo["cycle_nodes"]))
	return {"ok": errors.is_empty(), "errors": errors,
		"cycle_nodes": topo["cycle_nodes"], "order": topo["order"]}


func to_dict() -> Dictionary:
	var out_nodes: Array = []
	for node in nodes:
		var pos := node_position(int(node["id"]))
		out_nodes.append({"id": int(node["id"]), "kind": str(node["kind"]),
			"params": node["params"].duplicate(true),
			"inputs": node["inputs"].duplicate(),
			"position": [pos.x, pos.y]})
	return {"version": SCHEMA_VERSION, "kind": SCHEMA_KIND, "nodes": out_nodes}


func to_json() -> String:
	return JSON.stringify(to_dict(), "\t")


## Replace the graph from a parsed dictionary. Returns "" or an
## error message; on error the current graph is left untouched.
func from_dict(data: Variant) -> String:
	if typeof(data) != TYPE_DICTIONARY:
		return "PCG graph JSON must be an object"
	if int(data.get("version", 0)) != SCHEMA_VERSION:
		return "unsupported PCG graph version %s (expected %d)" % [
			str(data.get("version", "?")), SCHEMA_VERSION]
	if typeof(data.get("nodes")) != TYPE_ARRAY:
		return "PCG graph JSON has no 'nodes' array"
	var parsed: Array = []
	var max_id := -1
	for entry in data["nodes"]:
		if typeof(entry) != TYPE_DICTIONARY or not entry.has("id") \
				or not entry.has("kind"):
			return "each PCG node needs 'id' and 'kind'"
		var kind := str(entry["kind"])
		if not NODE_KINDS.has(kind):
			return "unknown PCG node kind '%s'" % kind
		var params: Dictionary = NODE_KINDS[kind]["defaults"].duplicate(true)
		if typeof(entry.get("params")) == TYPE_DICTIONARY:
			for key in entry["params"]:
				params[key] = entry["params"][key]
		var inputs: Array = []
		if typeof(entry.get("inputs")) == TYPE_ARRAY:
			for up in entry["inputs"]:
				inputs.append(int(up))
		var id := int(entry["id"])
		var pos: Array = []
		if typeof(entry.get("position")) == TYPE_ARRAY \
				and entry["position"].size() == 2:
			pos = [float(entry["position"][0]), float(entry["position"][1])]
		parsed.append({"id": id, "kind": kind, "params": params,
			"inputs": inputs, "position": pos})
		max_id = maxi(max_id, id)
	nodes = parsed
	_next_id = max_id + 1
	for node in nodes:
		if (node["position"] as Array).size() != 2:
			auto_layout()
			break
	return ""


func from_json(text: String) -> String:
	var json := JSON.new()
	if json.parse(text) != OK:
		return "invalid JSON: %s (line %d)" % [
			json.get_error_message(), json.get_error_line()]
	return from_dict(json.data)


## The canonical starter chain from the tork_pcg docs:
## NoiseField -> MaskThreshold -> Scatter -> Filter -> Jitter.
static func example() -> RefCounted:
	var model = load("res://addons/tork_editor/src/pcg_graph_model.gd").new()
	var noise: int = model.add_node("NoiseField")
	var mask: int = model.add_node("MaskThreshold")
	var scatter: int = model.add_node("Scatter")
	var filter_node: int = model.add_node("Filter")
	var jitter: int = model.add_node("Jitter")
	model.connect_nodes(noise, mask)
	model.connect_nodes(mask, scatter)
	model.connect_nodes(scatter, filter_node)
	model.connect_nodes(mask, filter_node)
	model.connect_nodes(filter_node, jitter)
	model.auto_layout()
	return model
