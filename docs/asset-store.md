# Tork Store: decentralised plugin and asset store

Capability without mandatory complexity, applied to
distribution: a game downloads only the plugins, assets and
modules it enables, and publishing needs no store server, no
account and no central hosting.

- **Browse:** https://aeoncorex-lab.github.io/tork-store/
- **Index:** https://github.com/AeonCoreX-Lab/tork-store

## Model

The store is an **index**, not a host — the same decentralised
pattern as a package registry index:

```text
Publisher repo (any git host)     artifacts on publisher hosting
        |                                   |
        v                                   v
tork-store index repo  ->  index.json (generated, checked in)
        |
        +--> Website (Astro + React, static)
        +--> Editor Tork Hub dock (browse)
        +--> Module Hub resolver -> tork.lock
             -> SHA-256-verified download -> offline cache
             -> export ships only enabled modules
```

- One TOML entry per package in the index repository
  (`index/packages/<name>.toml`): name, kind
  (plugin/asset/module/template), description, author, licence,
  category, tags, source repository (any git host), engine and
  platform compatibility, and versions with distribution
  (source/prebuilt/builtin). Prebuilt versions must carry an
  https artifact URL and a SHA-256 pin.
- Publishing is a pull request. CI validates the entry
  automatically (schema, mandatory licence, checksum pins,
  anti-typosquatting name rules); a maintainer reviews and
  merges manually. There is no auto-merge.
- Restricted components (FleX/XeSS class) are listed only with
  `never_default = true` and are never enabled implicitly.
  Default physics stays Jolt; daslang is the default scripting
  language with GDScript alongside.
- Anyone can mirror the index by forking it. The editor reads
  the project setting `tork/store_index_url`, so a project or
  organisation can point at its own mirror.

## Editor connection

The **Tork Hub** dock (`editor/tork_editor_plugin`) shows the
project lockfile plan and, below it, a Tork Store browse view
that fetches the index JSON and lists packages with kind,
version and licence. Buttons open the store website and the
**Godot Asset Library** side by side: Godot plugins and assets
remain available through upstream compatibility, while Tork
modules/Gems resolve through the Module Hub
([module-hub.md](module-hub.md)). Neither catalogue replaces
the other.

## Honest limits

- Free/open packages only for now: no payments or paid listings.
- Integrity is the SHA-256 pin plus maintainer review; publisher
  signatures are not implemented yet.
- The dock browses the index; installing runs through the
  Module Hub tooling with checksum verification, not the dock
  itself yet.
- The index starts with the official module entries; third-party
  listings arrive through the publish flow above.
