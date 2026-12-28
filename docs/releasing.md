# Releasing TorkEngine

Between releases the version in [`VERSION`](../VERSION) carries a `-dev`
suffix. Cutting a public release is a maintainer decision, made
deliberately — never by CI and never as a side effect of other work.
0.x releases are published as GitHub pre-releases; 1.0.0 will be the
first stable release.

## Version policy

- Semantic versioning: `MAJOR.MINOR.PATCH`.
- Between releases, `VERSION` holds the next version with a `-dev`
  suffix. A `-dev` version is never tagged or published.
- The changelog follows Keep a Changelog. Work lands under
  `## [Unreleased]` in [`CHANGELOG.md`](../CHANGELOG.md); no release
  version or date is written into the changelog before the release is
  actually cut.

## Cutting a release

1. Make sure `main` is green in CI and the working tree is clean.
2. Run the pre-tag audit and fix everything it reports:

   ```sh
   bash scripts/pre-tag-audit.sh
   ```

3. Walk the checklist below.
4. Cut the release:

   ```sh
   bash scripts/cut-release.sh X.Y.Z
   ```

   The script moves the Unreleased changelog entries under the new
   version, writes `VERSION`, re-runs the audit against that exact
   version, commits, tags `vX.Y.Z`, pushes, then bumps `VERSION` to the
   next `-dev`. Pushing the tag triggers `.github/workflows/release.yml`,
   which verifies tag against `VERSION`, extracts the changelog section
   as the release notes, and publishes the GitHub Release with a source
   archive and its SHA-256 checksum.

   Use `--dry-run` to see what would happen without changing anything.

## Pre-tag audit checklist

`scripts/pre-tag-audit.sh` automates the mechanical checks. Before
tagging, also confirm by eye:

- [ ] Changelog Unreleased entries describe everything user-visible
      since the last release, with honest limits stated.
- [ ] README and docs match reality: features, module count, build and
      export instructions, licence and attribution, honest limits.
- [ ] No stale version numbers anywhere: README, docs, editor
      `plugin.cfg`, example export presets, any Dockerfile `ARG`
      defaults, and sibling repositories that pin TorkEngine versions.
- [ ] `upstream.json` pin is the Godot revision this release was
      actually built and tested against; patches apply cleanly to it.
- [ ] Module registry, licence audit, and production-readiness docs are
      current; nothing optional-but-restricted (FleX, XeSS, vendor
      binaries) is a default or bundled.
- [ ] CI is green on the exact commit being tagged: module tests, GPU
      shader compile, editor build, export pipeline.
- [ ] The playable slice installs and runs on a real device, with
      TorkEngine splash and icon (no upstream branding).
- [ ] No secrets, tokens, or internal working notes in the tree.
