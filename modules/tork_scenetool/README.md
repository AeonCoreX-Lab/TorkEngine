# tork_scenetool — scene tooling (Rust)

Human-readable scene text, structural diffs, asset locks.
Zero dependencies. The format is line-based so `git diff` on a
scene file already shows what changed; this crate says it
structurally.

```text
# level 1
node Root type=Node3D
  node Player type=CharacterBody3D health=100 position=0,1,0
    node Camera type=Camera3D fov=75
  node Sun type=DirectionalLight3D energy=1.2
```

Modules:

- `scene` — parser and tree model. One node per line, exactly 2
  spaces of indentation per level (tabs are an error), `#`
  comments, unique sibling names, exactly one root. Property
  values are typed (bool/int/float/string; quoted strings may
  contain spaces), so `1.0` vs `1.00` compares equal while
  `1` vs `1.0` is a real change. Version-like strings (`1.2.3`)
  and `NaN` stay strings. Errors carry 1-based line numbers.
  `Scene::to_text` round-trips, including strings that look like
  numbers (`label="100"`).
- `diff` — structural diff by node path: added/removed node
  paths (whole subtrees listed), changed nodes with per-property
  old -> new (`None` = absent on that side). Sorted output.
- `locks` — asset lock table: one owner per asset, conflict
  errors naming the holder, owner-only release, separate
  `force_release` admin override, optional TTL on a
  caller-supplied logical clock with takeover reporting (a
  crashed editor cannot lock an asset forever).
- `summary` — git-status-friendly rendering: `A`/`D`/`M`/`L`
  lines plus counts, deterministic for snapshot tests and commit
  messages.

## Honest limits

- **No stable node identity.** Nodes are identified by path, so a
  rename or reparent reads as remove + add. Tracking identity
  through renames would need persistent IDs in the format, which
  trades away the plain-text readability this format exists for.
- The format is a scene *description* layer, not Godot's `.tscn`:
  no resources, signals, instanced scenes, or property paths.
  Mapping onto Godot scene files is editor wiring, not here.
- Property values are scalars and strings; vectors like `0,1,0`
  are opaque strings. The diff compares them stably but does not
  understand them.
- Locks are an in-memory table with a logical clock: persistence,
  networking between editors, and authentication of owners are
  the collaboration layer's job. A lock is advisory — nothing
  here stops a process that ignores the table.
- Parser is strict by design (tabs, odd indentation, duplicate
  siblings/properties all error). That is deliberate for files
  under version control, but it will reject hand-edited scenes a
  lenient parser would accept.
