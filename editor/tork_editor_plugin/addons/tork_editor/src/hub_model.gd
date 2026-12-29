@tool
extends RefCounted
## Tork Module Hub model for the editor: parses a project
## tork.lock (see modules/tork_hub, docs/module-hub.md) and, given
## the set of artifact digests present in the offline cache,
## produces the download-on-demand action list the hub dock shows.
## Pure logic, no network and no file writes: downloading itself
## is done by the hub tooling, which verifies every pack against
## the lockfile SHA-256 pin before it enters the cache. It also
## parses the decentralised Tork Store index (index.json from the
## tork-store repository, docs/asset-store.md) for the dock's
## browse view.

## Returns {ok: bool, error: String, engine: String,
## platform: String, modules: Array[Dictionary]} where each module
## is {name, version, distribution, artifact, sha256}.
static func parse_lockfile(text: String) -> Dictionary:
	var result := {"ok": false, "error": "", "engine": "", "platform": "", "modules": []}
	var current: Dictionary = {}
	var has_current := false
	for raw_line in text.split("\n"):
		var line := raw_line.split("#")[0].strip_edges()
		if line.is_empty():
			continue
		if line == "[[module]]":
			if has_current:
				result.modules.append(current)
			current = {"name": "", "version": "", "distribution": "prebuilt",
					"artifact": "", "sha256": ""}
			has_current = true
			continue
		var eq := line.find("=")
		if eq < 0:
			result.error = "bad lockfile line: " + line
			return result
		var key := line.substr(0, eq).strip_edges()
		var value := line.substr(eq + 1).strip_edges().trim_prefix("\"").trim_suffix("\"")
		if not has_current:
			match key:
				"engine":
					result.engine = value
				"platform":
					result.platform = value
				"version":
					if value != "1":
						result.error = "unsupported lockfile version " + value
						return result
		else:
			match key:
				"name", "version", "distribution", "artifact", "sha256":
					current[key] = value
	if has_current:
		result.modules.append(current)
	for m in result.modules:
		if String(m.name).is_empty():
			result.error = "locked module without a name"
			return result
		if m.distribution == "prebuilt" and String(m.sha256).length() != 64:
			result.error = "locked prebuilt module '" + String(m.name) + "' has no sha256 pin"
			return result
	result.ok = true
	return result


## cached_digests: Dictionary used as a set (digest -> true).
## Returns Array of {name, action} with action one of
## "cached", "download", "no-download".
static func plan_actions(modules: Array, cached_digests: Dictionary) -> Array:
	var actions: Array = []
	for m in modules:
		var action := "no-download"
		if m.distribution == "prebuilt":
			action = "cached" if cached_digests.has(String(m.sha256).to_lower()) else "download"
		actions.append({"name": m.name, "version": m.version, "action": action,
				"artifact": m.artifact, "sha256": m.sha256})
	return actions


static func summary(actions: Array) -> String:
	var downloads := 0
	var cached := 0
	for a in actions:
		if a.action == "download":
			downloads += 1
		elif a.action == "cached":
			cached += 1
	if downloads == 0:
		return "All %d locked modules are available offline." % actions.size()
	return "%d module pack(s) to download, %d already cached." % [downloads, cached]


## Asset Store sources shipped by default. The Godot official
## source stays first because the Asset Store tab selects the
## first repository in asset_store/available_urls; Tork Store is
## registered beside it, never instead of it (the Godot Asset
## Library/Store remains available for Godot addons, while Tork
## packages resolve through the Module Hub).
const GODOT_ASSET_STORE_NAME := "godotengine.org (Official)"
const GODOT_ASSET_STORE_URL := "https://store.godotengine.org/api/v1"
const TORK_STORE_NAME := "Tork Store"
const TORK_STORE_API_URL := \
		"https://aeoncorex-lab.github.io/tork-store/api/v1"


## Merges the shipped Asset Store sources into an existing
## asset_store/available_urls dictionary: Godot official first
## (selected default), Tork Store second, then any custom
## sources the user added, in their existing order. Stale URLs
## under the two shipped names are refreshed to the canonical
## ones. Pure logic; the plugin applies it once per install.
static func merge_asset_store_sources(
		existing: Dictionary) -> Dictionary:
	var merged := {}
	merged[GODOT_ASSET_STORE_NAME] = GODOT_ASSET_STORE_URL
	merged[TORK_STORE_NAME] = TORK_STORE_API_URL
	for key in existing:
		var source_name := String(key)
		if source_name == GODOT_ASSET_STORE_NAME \
				or source_name == TORK_STORE_NAME:
			continue
		merged[source_name] = existing[key]
	return merged


## Parses a Tork Store index.json document (schema 1 or 2; the
## live index is schema 2, which adds publishers and mandatory
## per-version signatures). Returns
## {ok: bool, error: String, packages: Array[Dictionary]} where
## each package is {name, title, kind, description, licence,
## version, distribution, repository, never_default, publisher,
## signed}.
static func parse_store_index(text: String) -> Dictionary:
	var result := {"ok": false, "error": "", "packages": []}
	var parsed: Variant = JSON.parse_string(text)
	if typeof(parsed) != TYPE_DICTIONARY:
		result.error = "store index is not a JSON object"
		return result
	var schema := int(parsed.get("schema", 0))
	if schema != 1 and schema != 2:
		result.error = "unsupported store index schema"
		return result
	for entry in parsed.get("packages", []):
		if typeof(entry) != TYPE_DICTIONARY:
			continue
		var pkg: Dictionary = entry.get("package", {})
		var versions: Array = entry.get("versions", [])
		var latest: Dictionary = {}
		if not versions.is_empty():
			latest = versions[versions.size() - 1]
		var policy: Dictionary = entry.get("policy", {})
		var source: Dictionary = entry.get("source", {})
		if String(pkg.get("name", "")).is_empty():
			continue
		result.packages.append({
			"name": String(pkg.get("name", "")),
			"title": String(pkg.get("title", pkg.get("name", ""))),
			"kind": String(pkg.get("kind", "")),
			"description": String(pkg.get("description", "")),
			"licence": String(pkg.get("licence", "")),
			"version": String(latest.get("version", "")),
			"distribution": String(latest.get("distribution", "")),
			"repository": String(source.get("repository", "")),
			"never_default": bool(policy.get("never_default", false)),
			"publisher": String(pkg.get("publisher", "")),
			"signed": not String(
					latest.get("signature", "")).is_empty(),
		})
	result.ok = true
	return result
