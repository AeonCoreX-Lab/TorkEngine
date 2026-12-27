# Contributing to TorkEngine

TorkEngine is a young, modular game engine built by AeonCoreX on a pinned
Godot 4.8 foundation. Contributions are welcome — bug reports, fixes,
modules, docs, and well-argued proposals. This guide explains how work
flows through the project so reviews stay fast and fair.

Please also read the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ground rules

These come from how the engine is built; a change that breaks one will
not be merged without a very good reason discussed first:

- **One renderer.** Rendering goes through Godot's `RenderingDevice`.
  New render work is a pass or compute stage on top of it, never a
  second renderer.
- **Light core, optional Gems.** Heavy native/GPU backends sit behind
  compile-time feature flags; ordinary modules toggle at runtime.
  Disabling a module must never break the core build, and exports ship
  only enabled modules.
- **Modular from the start.** No giant single files. A new system is a
  module with its own tests, not an addition to a monolith.
- **Real implementations.** No stubs or demos presented as finished
  work. If something is partial, say so plainly in the PR and docs —
  honest limits are a feature of this project.
- **Licence first.** Any new dependency needs its licence verified from
  the primary source and recorded in `docs/licence-audit.md` before
  code lands. Restricted or vendor-binary components (for example FleX
  or XeSS) are optional only and never defaults. Default physics is
  Jolt; default scripting is daslang alongside GDScript.
- **Research before implementing.** For a new system, read the primary
  papers or official docs first, cite them in the design notes, and
  implement the ideas in TorkEngine's own style. Never copy another
  project's code unless its licence clearly allows it and attribution
  is recorded.

## Reporting bugs

Use the **Bug report** issue form. One issue per bug. Search existing
issues first — duplicates get closed in favour of the original.

A good report includes:

- the exact TorkEngine version or commit, and the platform;
- steps to reproduce, expected behaviour, and actual behaviour;
- a **minimal reproduction project** whenever the bug needs a scene or
  assets to trigger — strip everything unrelated;
- logs or screenshots where they help.

Reports that cannot be reproduced may be closed after a request for the
missing information goes unanswered.

## Proposing features

Use the **Feature proposal** issue form — proposals are separate from
bug reports so the tracker stays triageable. One proposal per feature,
and every proposal must be tied to a real use case: what you are trying
to build, and where the engine currently falls short.

Large or architectural changes (new backend, new default, breaking
API, changes to the patch layer or module system) go through a short
design document first — an RFC in [`docs/rfcs/`](docs/rfcs/README.md).
The RFC reaches agreement on the design before implementation, so
nobody builds for weeks something that will not be merged. Questions
and half-formed ideas belong in Discussions. Small, obvious fixes can
go straight to a PR.

## Pull requests

1. Fork, branch from `main`, keep the PR to one topic. Small PRs review
   fast; sprawling ones stall.
2. Fill in the PR template: what changed, why, how it was tested, and
   any honest limits.
3. Link the issue it addresses with a closing keyword in the PR
   description (`Fixes #123`), not in the title.
4. Include tests for new behaviour and bug fixes. Module changes run
   the module test suite; editor changes run the editor harness;
   workflow changes must keep every workflow file parsing.
5. Update docs and `CHANGELOG.md` (`## [Unreleased]`) in the same PR
   when behaviour visible to users changes.
6. Sign off your commits (`git commit -s`). The sign-off certifies you
   have the right to contribute the work under the project licence
   (Developer Certificate of Origin).
7. CI must be green and a maintainer must approve before merge.
   Contributors do not merge their own PRs.

Commit messages: short imperative title (under ~72 characters), blank
line, then the reasoning if it is not obvious. English throughout —
code, comments, docs, and commit messages.

## Triage

New issues arrive labelled `need-triage`. Maintainers confirm, label by
area (for example `area/physics`, `area/editor`, `area/rendering`), and
either accept, ask for more information, or close with a reason.
Proposals that gather real use cases move forward; proposals without
one may be closed and can be reopened when a use case appears.

## Releases

Releases are cut deliberately by maintainers — see
[docs/releasing.md](docs/releasing.md). Contributors never need to bump
versions or write release dates; changelog entries go under
`## [Unreleased]`.
