#!/usr/bin/env python3
"""TorkEngine asset pipeline validator + manifest emitter.

Scans an assets directory, validates every file against the allowed
extensions and per-kind size caps, computes SHA-256 hashes, and emits
a deterministic JSON manifest. Standard library only.

This is the gate before cooking: validated assets then go through
`tork_import` (meshes/scenes), `tork_basis` (textures to KTX2/Basis)
and meshoptimizer (mesh simplification/LOD). See
docs/asset-pipeline.md for the full import flow and the
licence/attribution rule.

Usage:
    scripts/asset-pipeline.py examples/playable_slice/assets
    scripts/asset-pipeline.py path/to/assets --out manifest.json
    scripts/asset-pipeline.py path/to/assets --require-attribution

Exit codes: 0 = valid, manifest emitted; 2 = validation failed
(unknown extension, oversize, empty file, missing attribution);
1 = usage / IO error. On validation failure no manifest is written.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

MIB = 1024 * 1024

# Extension -> asset kind. Anything not listed here (and not skipped
# metadata, below) fails validation: adding a new format is a
# deliberate pipeline decision, not an accident.
KIND_BY_EXTENSION = {
    # Meshes: native OBJ/glTF in tork_import, the rest via its
    # opt-in Assimp backend.
    ".obj": "mesh",
    ".gltf": "mesh",
    ".glb": "mesh",
    ".fbx": "mesh",
    ".dae": "mesh",
    ".stl": "mesh",
    ".ply": "mesh",
    ".3ds": "mesh",
    ".x": "mesh",
    ".blend": "mesh",
    # Textures: cooked to KTX2/Basis by tork_basis where applicable.
    ".png": "texture",
    ".jpg": "texture",
    ".jpeg": "texture",
    ".webp": "texture",
    ".tga": "texture",
    ".exr": "texture",
    ".hdr": "texture",
    ".svg": "texture",
    ".ktx2": "texture",
    ".basis": "texture",
    # Audio.
    ".wav": "audio",
    ".ogg": "audio",
    ".mp3": "audio",
    ".flac": "audio",
    # Scenes.
    ".tscn": "scene",
    ".scn": "scene",
}

# Per-kind size caps for a single source asset. Generous for source
# art, tight enough to catch an accidental uncompressed dump.
DEFAULT_MAX_BYTES = {
    "mesh": 64 * MIB,
    "texture": 32 * MIB,
    "audio": 32 * MIB,
    "scene": 16 * MIB,
}

# Metadata that lives beside assets but is not itself an asset:
# attribution/licence records, Godot import sidecars, script UIDs.
SKIPPED_SUFFIXES = {".md", ".txt", ".import", ".uid", ".license"}
SKIPPED_NAMES = {"ATTRIBUTION.md", "README.md", "LICENSE", "LICENSE.md"}
SKIPPED_DIRS = {".godot", ".git", "__pycache__"}


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def scan(root: Path, max_bytes: dict[str, int],
         require_attribution: bool) -> tuple[dict, list[str]]:
    assets: list[dict] = []
    skipped: list[str] = []
    errors: list[str] = []

    files = sorted(
        p for p in root.rglob("*")
        if p.is_file()
        and not any(part in SKIPPED_DIRS for part in p.relative_to(root).parts)
    )
    for path in files:
        relative = path.relative_to(root).as_posix()
        suffix = path.suffix.lower()
        if path.name in SKIPPED_NAMES or suffix in SKIPPED_SUFFIXES:
            skipped.append(relative)
            continue
        kind = KIND_BY_EXTENSION.get(suffix)
        if kind is None:
            errors.append(
                f"{relative}: unknown extension '{suffix or '(none)'}' "
                f"(allowed: {', '.join(sorted(KIND_BY_EXTENSION))})")
            continue
        size = path.stat().st_size
        if size == 0:
            errors.append(f"{relative}: empty file")
            continue
        cap = max_bytes[kind]
        if size > cap:
            errors.append(
                f"{relative}: {size} bytes exceeds {kind} cap of {cap} bytes")
            continue
        assets.append({
            "path": relative,
            "kind": kind,
            "size": size,
            "sha256": sha256_of(path),
        })

    if require_attribution:
        attribution = root / "ATTRIBUTION.md"
        if not attribution.is_file():
            errors.append(
                "ATTRIBUTION.md missing at assets root "
                "(--require-attribution): every asset needs a recorded "
                "licence, CC0/royalty-free or otherwise")
        else:
            text = attribution.read_text(encoding="utf-8", errors="replace")
            for asset in assets:
                if asset["path"] not in text:
                    errors.append(
                        f"{asset['path']}: no row in ATTRIBUTION.md "
                        "(record source, author and licence)")

    assets.sort(key=lambda a: a["path"])
    manifest = {
        "version": 1,
        "root": root.name,
        "asset_count": len(assets),
        "total_bytes": sum(a["size"] for a in assets),
        "assets": assets,
        "skipped": sorted(skipped),
    }
    return manifest, errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Validate a TorkEngine assets directory and emit "
                    "a JSON manifest (path, kind, size, sha256).")
    parser.add_argument("assets_dir", help="directory to scan, recursively")
    parser.add_argument("--out", metavar="FILE",
                        help="write manifest JSON to FILE instead of stdout")
    parser.add_argument("--require-attribution", action="store_true",
                        help="fail unless ATTRIBUTION.md at the assets root "
                             "has a row for every asset")
    parser.add_argument("--max-file-bytes", type=int, metavar="N",
                        help="override every per-kind size cap with N bytes "
                             "(mainly for tests / tight mobile budgets)")
    args = parser.parse_args(argv)

    root = Path(args.assets_dir)
    if not root.is_dir():
        print(f"asset-pipeline: not a directory: {root}", file=sys.stderr)
        return 1

    max_bytes = dict(DEFAULT_MAX_BYTES)
    if args.max_file_bytes is not None:
        if args.max_file_bytes <= 0:
            print("asset-pipeline: --max-file-bytes must be positive",
                  file=sys.stderr)
            return 1
        max_bytes = {kind: args.max_file_bytes for kind in max_bytes}

    manifest, errors = scan(root, max_bytes, args.require_attribution)
    if errors:
        for error in errors:
            print(f"asset-pipeline: ERROR {error}", file=sys.stderr)
        print(f"asset-pipeline: FAILED with {len(errors)} error(s); "
              "no manifest written", file=sys.stderr)
        return 2

    text = json.dumps(manifest, indent=2) + "\n"
    if args.out:
        Path(args.out).write_text(text, encoding="utf-8")
        print(f"asset-pipeline: OK {manifest['asset_count']} asset(s), "
              f"{manifest['total_bytes']} bytes -> {args.out}")
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
