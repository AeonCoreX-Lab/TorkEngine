<!-- One PR, one topic. Small PRs review fast. -->

## Objective

<!-- The problem this solves. Link the issue with a closing keyword,
     e.g. "Fixes #123", here in the description. Link the RFC if the
     change implements one. -->

## Solution

<!-- What changed, and why this approach over the alternatives. -->

## Testing

<!-- Commands run and their results. Module changes: module tests.
     Editor changes: editor harness. State what was NOT verified,
     and how a reviewer can test it. -->

## Showcase

<!-- Optional: screenshots or video for visual changes, at desktop
     and narrow widths. Delete this section if not applicable. -->

## Migration guide

<!-- Optional: what breaks for existing projects and how they move
     over. Delete this section if nothing breaks. -->

## Checklist

- [ ] Tests added or updated for the new behaviour
- [ ] Docs updated where user-visible behaviour changed
- [ ] `CHANGELOG.md` entry added under `## [Unreleased]`
- [ ] New dependency (if any): licence verified from the primary
      source and recorded in `docs/licence-audit.md`; restricted or
      vendor components are optional and never default
- [ ] Module can be disabled without breaking the core build
      (heavy backends behind compile-time flags)
- [ ] Honest limits stated — nothing partial presented as finished
- [ ] Commits signed off (`git commit -s`)
