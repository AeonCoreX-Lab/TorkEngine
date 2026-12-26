# tork_narrative — Ink narrative runtime subset (Rust)

An own Rust implementation of a practical subset of the
[Ink](https://www.inklestudios.com/ink/) runtime (Ink by inkle is
MIT-licensed; this module contains no Ink code — it implements the
documented inklecate JSON format, parsed with `serde_json`). For
dialogue/quest/story content in TorkEngine: author in Ink, compile with
inklecate to JSON, run here.

```rust
use tork_narrative::Story;

let mut story = Story::from_json(json)?;
while story.can_continue() {
    println!("{}", story.continue_line()?);   // tags: story.current_tags()
}
for choice in story.current_choices() {
    println!("{}. {}", choice.index + 1, choice.text);
}
story.choose_choice_index(0)?;
let saved = story.save_state();               // JSON, load_state() restores
```

## Covered

- inklecate JSON (`inkVersion` ≤ 21): container tree, named
  sub-containers (knots, stitches, gathers `g-0`, choice bodies `c-0`),
  `#f`/`#n` metadata, `global decl` variable declarations.
- Text, newline, glue (`<>`), tags (`{"#": ...}`), string interpolation
  via `ev`/`out` and `str`/`/str` captures.
- Choices: start/choice-only content, conditions, once-only,
  invisible default (auto-taken when no visible choice remains).
  Choices following a line are collected before `continue_line`
  returns, so `current_choices()` is valid immediately.
- Diverts: absolute (`knot.stitch`), relative (`.^.^.g-0`),
  conditional (`"c": true`), variable diverts, `END`/`DONE`, tunnels
  (`->t->` / `->->`), function calls (`f()`), external functions
  (`x()`) bound to Rust closures via `bind_external`.
- Variables, temps, assignment; native operators `+ - * / % == != < >
  <= >= && || ! _ min max pow floor ceil int float`; string concat.
- Conditional text in its compiled form (conditional divert to a
  sub-container, both branches tested).
- Visit counts (`CNT?`, `readc`, `visit`), turn index (`turn`,
  `turns`), `choiceCnt`, seeded random (`rnd`/`srnd`, deterministic
  xorshift), `get_variable`/`set_variable`, `visit_count`.
- Save/load of the full execution state as versioned JSON (position,
  variables, visits, pending choices, once-only memory, call stack,
  RNG). External bindings are code and are kept across load.
- Step limit: a divert loop errors instead of hanging.

## Honest limits — not the full Ink spec

- **Lists are not implemented.** `listDefs` names are parsed, but a
  list value or list operator (`?`, `?^`, `L^`, …) reached during
  execution returns `NarrativeError::Unsupported`. Same for
  **sequences** (`seq`), **threads** (`thread`), and **variable
  pointers** (`^var`). Unsupported nodes never silently produce wrong
  text; the story still loads and only fails if execution reaches them.
- The fixture (`fixtures/gate.json`) is **hand-compiled** to the
  inklecate JSON structure for the source in `fixtures/gate.ink`; it
  was not produced by running inklecate, and no real inklecate output
  has been tested against this runtime yet. Relative-path resolution
  follows the `.^.^.g-0` convention (climb from the node's own
  position); if a future inklecate version changes conventions, paths
  are the first thing to re-check.
- Function-call return values follow the stack convention (value left
  on the eval stack, `->->` returns); this is best-effort and untested
  against real compiler output.
- Dynamic tags (tag text built with `str` captures), `visit` counts
  for containers entered by fall-through rather than divert, and
  multi-flow (Ink's parallel flows API) are not covered.
- `continue_line` look-ahead may execute (and roll back) nodes after a
  newline; external functions with side effects could observe that.
  Keep externals pure.

## Tests and example

11 integration tests (`tests/narrative.rs`): intro/tags/variable
output, conditional choice hidden/shown, once-only, conditional text
both branches, invisible default, tunnel + external + temps, glue,
arithmetic, seeded random, save/load mid-story, unsupported-feature
errors, parse errors. Example: `cargo run --release --example play`
plays the gate fixture with a scripted choice path.

Licence: MIT (AeonCoreX). Ink itself is MIT © inkle; no Ink code is
included. `serde_json` is MIT/Apache-2.0.
