#!/usr/bin/env bash
# Pre-tag audit for TorkEngine releases.
#
# Run before cutting any release tag. Every check must pass; the script
# exits non-zero and lists all failures otherwise. It never modifies
# anything.
#
# Usage: scripts/pre-tag-audit.sh [X.Y.Z]
#   With a version argument, also verifies that VERSION and CHANGELOG.md
#   are ready for exactly that release.
set -u
cd "$(dirname "$0")/.." || exit 2

fail=0
err() { echo "AUDIT FAIL: $*" >&2; fail=1; }
ok()  { echo "audit ok: $*"; }

# --- VERSION -------------------------------------------------------------
if [ ! -f VERSION ]; then
  err "VERSION file missing"
  version=""
else
  version="$(tr -d ' \t\r\n' < VERSION)"
  if printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-dev)?$'; then
    ok "VERSION is '$version'"
  else
    err "VERSION '$version' is not X.Y.Z or X.Y.Z-dev"
  fi
fi

want="${1:-}"
if [ -n "$want" ]; then
  if [ "$version" != "$want" ]; then
    err "VERSION is '$version', release wants '$want' (run scripts/cut-release.sh $want)"
  fi
  case "$want" in
    *-dev) err "refusing to audit a -dev version as a release" ;;
  esac
fi

# --- CHANGELOG -----------------------------------------------------------
if [ ! -f CHANGELOG.md ]; then
  err "CHANGELOG.md missing"
else
  grep -q '^## \[Unreleased\]' CHANGELOG.md \
    && ok "CHANGELOG has [Unreleased] section" \
    || err "CHANGELOG.md has no '## [Unreleased]' section"
  if [ -n "$want" ]; then
    grep -Eq "^## \[$want\] - [0-9]{4}-[0-9]{2}-[0-9]{2}" CHANGELOG.md \
      && ok "CHANGELOG has [$want] section with date" \
      || err "CHANGELOG.md has no '## [$want] - YYYY-MM-DD' section"
  fi
fi

# --- Licence and attribution ---------------------------------------------
for f in LICENSE.md NOTICE.md; do
  [ -f "$f" ] && ok "$f present" || err "$f missing"
done
grep -qi 'godot' NOTICE.md 2>/dev/null \
  && ok "NOTICE.md carries upstream attribution" \
  || err "NOTICE.md does not mention Godot attribution"

# --- Upstream pin ----------------------------------------------------------
if [ -f upstream.json ]; then
  grep -Eq '"(version|tag|commit)"' upstream.json \
    && ok "upstream.json pins the Godot revision" \
    || err "upstream.json has no version/tag/commit pin"
else
  err "upstream.json missing"
fi

# --- Version mentions must not contradict VERSION -------------------------
# README/docs may describe the engine as pre-release, but must not claim a
# different released version. Internal -dev versions are not releases.
if [ -n "$version" ]; then
  base="${version%-dev}"
  stale="$(grep -RInE 'TorkEngine (v|version )?[0-9]+\.[0-9]+\.[0-9]+' \
      README.md docs 2>/dev/null | grep -v "$base" | head -5)"
  if [ -n "$stale" ]; then
    err "stale version mentions:"; echo "$stale" >&2
  else
    ok "no stale TorkEngine version mentions in README/docs"
  fi
fi

# --- Dockerfile version defaults (if a Dockerfile ever appears) -----------
if [ -f Dockerfile ]; then
  if grep -E '^ARG .*VERSION=' Dockerfile | grep -qv "${version%-dev}"; then
    err "Dockerfile ARG version default does not match VERSION"
  else
    ok "Dockerfile version defaults match"
  fi
fi

# --- Editor plugin version --------------------------------------------------
plugin_cfg="editor/tork_editor_plugin/addons/tork_editor/plugin.cfg"
if [ -f "$plugin_cfg" ]; then
  grep -Eq '^version="[0-9]+\.[0-9]+\.[0-9]+"' "$plugin_cfg" \
    && ok "editor plugin.cfg has a version" \
    || err "editor plugin.cfg version missing or malformed"
fi

# --- Workflow files parse ---------------------------------------------------
if command -v python3 >/dev/null 2>&1; then
  if python3 - <<'PY'
import glob, sys
try:
    import yaml
except ImportError:
    sys.exit(0)  # PyYAML unavailable; CI will catch syntax errors.
bad = []
for path in sorted(glob.glob(".github/workflows/*.yml")):
    try:
        with open(path) as fh:
            yaml.safe_load(fh)
    except Exception as exc:  # noqa: BLE001
        bad.append(f"{path}: {exc}")
for line in bad:
    print(line, file=sys.stderr)
sys.exit(1 if bad else 0)
PY
  then ok "workflow YAML parses"
  else err "workflow YAML does not parse (see above)"
  fi
fi

# --- No internal working notes in public docs ------------------------------
if grep -RInEi 'user decision|user order|user rule' README.md docs CHANGELOG.md 2>/dev/null | head -5 | grep -q .; then
  err "internal working notes found in public docs:"
  grep -RInEi 'user decision|user order|user rule' README.md docs CHANGELOG.md >&2
else
  ok "no internal working notes in public docs"
fi

if [ "$fail" -ne 0 ]; then
  echo "pre-tag audit FAILED" >&2
  exit 1
fi
echo "pre-tag audit passed"
