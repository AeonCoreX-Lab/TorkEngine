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


## Parses a Tork Store index.json document. Returns
## {ok: bool, error: String, packages: Array[Dictionary]} where
## each package is {name, title, kind, description, licence,
## version, distribution, repository, never_default}.
static func parse_store_index(text: String) -> Dictionary:
	var result := {"ok": false, "error": "", "packages": []}
	var parsed: Variant = JSON.parse_string(text)
	if typeof(parsed) != TYPE_DICTIONARY:
		result.error = "store index is not a JSON object"
		return result
	if int(parsed.get("schema", 0)) != 1:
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
		})
	result.ok = true
	return result
