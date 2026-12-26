# Upstream sync process

When a new Godot stable release lands:

1. Update `upstream.json` (tag + commit) in a dedicated commit.
2. `rm -rf upstream && scripts/fetch-upstream.sh`
3. `scripts/apply-patches.sh` — fix any patch that no longer applies;
   keep each patch minimal and re-check it still does only its one job.
4. `scripts/build-linux.sh && scripts/smoke-headless.sh`
5. Export-test Android + desktop on a real device before adopting the pin
   for game work.

Never carry local edits inside `upstream/` — every change must exist as a
patch in `patches/` or an asset in `branding/`, or it will be lost on sync.
