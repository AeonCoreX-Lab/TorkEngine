@tool
extends RefCounted
## Pure-logic model for the "Tork ECS" dock: parse + summarise an
## ECS snapshot JSON document (schema in ecs_inspector.gd /
## plugin README). No UI and no file access here, so the
## headless harness can exercise it directly.
##
## Summary: entity count, capture time, per-component counts
## with coverage %, archetypes (distinct component sets in the
## entity sample, largest first), sample statistics, and honest
## warnings (unsupported version, entity_count smaller than the
## sample, duplicate entity ids, component counts derived from
## the sample because the file carried none). Nothing is
## invented: missing data stays missing and is labelled.

const SUPPORTED_VERSION := 1


## Parse snapshot text. Returns {ok, error, snapshot} where
## snapshot is the summarise() dictionary when ok.
static func parse(text: String) -> Dictionary:
	var json := JSON.new()
	if json.parse(text) != OK:
		return {"ok": false, "snapshot": {},
			"error": "not valid JSON: %s (line %d)" % [
				json.get_error_message(), json.get_error_line()]}
	if typeof(json.data) != TYPE_DICTIONARY:
		return {"ok": false, "snapshot": {},
			"error": "snapshot must contain a JSON object at the top level"}
	return {"ok": true, "error": "", "snapshot": summarise(json.data)}


static func summarise(data: Dictionary) -> Dictionary:
	var warnings: Array = []
	var version := int(data.get("version", 0))
	if version != SUPPORTED_VERSION:
		warnings.append("snapshot version %d (dock understands %d); " \
			% [version, SUPPORTED_VERSION]
			+ "showing known fields only")
	var entities: Array = data.get("entities", []) \
		if typeof(data.get("entities")) == TYPE_ARRAY else []
	var entity_count := int(data.get("entity_count", entities.size()))
	if entity_count < entities.size():
		warnings.append("entity_count %d is smaller than the %d-entity " \
			% [entity_count, entities.size()]
			+ "sample; treating the sample as the count")
		entity_count = entities.size()

	var counts := _component_counts(data.get("components", {}), entities)
	if counts["derived"] and not entities.is_empty():
		warnings.append("no component counts in file; counts derived " \
			+ "from the entity sample")
	var component_rows: Array = []
	for component_name in counts["counts"]:
		var count := int(counts["counts"][component_name])
		component_rows.append({"name": component_name, "count": count,
			"coverage": float(count) / maxf(float(entity_count), 1.0)})
	component_rows.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		if a["count"] != b["count"]:
			return a["count"] > b["count"]
		return str(a["name"]) < str(b["name"]))

	# Archetypes + duplicate ids + components-per-entity, from
	# the sample only (labelled as such in the dock).
	var archetype_counts := {}
	var seen_ids := {}
	var duplicate_ids := 0
	var component_total := 0
	for entity in entities:
		if typeof(entity) != TYPE_DICTIONARY:
			continue
		var comps: Array = entity.get("components", []) \
			if typeof(entity.get("components")) == TYPE_ARRAY else []
		var names: Array = []
		for component_name in comps:
			names.append(str(component_name))
		names.sort()
		component_total += names.size()
		var signature := ", ".join(names) if not names.is_empty() \
			else "(no components)"
		archetype_counts[signature] = \
			int(archetype_counts.get(signature, 0)) + 1
		if entity.has("id"):
			var id := str(entity["id"])
			if seen_ids.has(id):
				duplicate_ids += 1
			seen_ids[id] = true
	if duplicate_ids > 0:
		warnings.append("%d duplicate entity id(s) in the sample" \
			% duplicate_ids)
	var archetypes: Array = []
	for signature in archetype_counts:
		archetypes.append({"signature": signature,
			"count": int(archetype_counts[signature])})
	archetypes.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		if a["count"] != b["count"]:
			return a["count"] > b["count"]
		return str(a["signature"]) < str(b["signature"]))

	return {
		"version": version,
		"captured_at": str(data.get("captured_at", "")),
		"entity_count": entity_count,
		"entities": entities,
		"sample_size": entities.size(),
		"sample_coverage": float(entities.size())
			/ maxf(float(entity_count), 1.0),
		"components": component_rows,
		"archetypes": archetypes,
		"avg_components_per_entity": float(component_total)
			/ maxf(float(entities.size()), 1.0),
		"warnings": warnings,
	}


## Entities whose id or component names match a search query
## (case-insensitive substring; empty query = whole sample).
static func filter_entities(entities: Array, query: String) -> Array:
	var needle := query.strip_edges().to_lower()
	if needle.is_empty():
		return entities.duplicate()
	var out: Array = []
	for entity in entities:
		if typeof(entity) != TYPE_DICTIONARY:
			if str(entity).to_lower().contains(needle):
				out.append(entity)
			continue
		if str(entity.get("id", "")).to_lower().contains(needle):
			out.append(entity)
			continue
		var comps: Array = entity.get("components", []) \
			if typeof(entity.get("components")) == TYPE_ARRAY else []
		for component_name in comps:
			if str(component_name).to_lower().contains(needle):
				out.append(entity)
				break
	return out


## Accept {"name": count} or [{"name": n, "count": c}]; if the
## snapshot has neither, derive counts from the entity sample.
## Returns {counts: {name: count}, derived: bool}.
static func _component_counts(raw: Variant, entities: Array) -> Dictionary:
	var counts := {}
	if typeof(raw) == TYPE_DICTIONARY:
		for key in raw:
			counts[str(key)] = int(raw[key])
	elif typeof(raw) == TYPE_ARRAY:
		for entry in raw:
			if typeof(entry) == TYPE_DICTIONARY and entry.has("name"):
				counts[str(entry["name"])] = int(entry.get("count", 0))
	if not counts.is_empty():
		return {"counts": counts, "derived": false}
	for entity in entities:
		if typeof(entity) == TYPE_DICTIONARY \
				and typeof(entity.get("components")) == TYPE_ARRAY:
			for component_name in entity["components"]:
				var key := str(component_name)
				counts[key] = int(counts.get(key, 0)) + 1
	return {"counts": counts, "derived": true}
