# TorkEngine

AeonCoreX-এর নিজস্ব game engine — Godot 4.8-এর ওপর ভিত্তি করে, নিজস্ব
branding ও patch layer সহ। লক্ষ্য: native phone/PC game (প্রথম প্রকল্প:
stylized zoo simulation), যেখানে দরকার সেখানে ECS-ধরনের simulation core।

> Status: **bootstrap + ECS core v1 (2026-12-26)** — upstream pin, branding
> patch, build scripts, headless smoke, আর Bevy-inspired ECS simulation
> core (`modules/tork_ecs/`) তৈরি ও smoke-verified। পরিকল্পনা
> `docs/roadmap.md`-তে।

## Architecture (Brave model)

এই repo Godot-এর পুরো source vendor করে না। বরং:

- `upstream.json` — pinned upstream (Godot `4.8-stable`, commit `6b1d992`)
- `patches/` — ছোট, reviewable patch layer (branding, পরে ECS/customisation)
- `branding/` — logo, splash, app icon (asset overlay)
- `scripts/` — fetch upstream → apply patches → build → smoke test
- `docs/` — architecture, upstream-sync প্রক্রিয়া, roadmap
- `modules/tork_ecs/` — ECS simulation core (Bevy-inspired, Godot bridge সহ)
- `examples/smoke/` — headless যাচাইয়ের ছোট project (ECS scenario সহ)

Upstream update এলে pin বদলে patch আবার বসানো হয় — conflict ছোট থাকে।

## Build (Linux)

```sh
scripts/fetch-upstream.sh     # pinned Godot source -> upstream/
scripts/apply-patches.sh      # patches/ + branding overlay
scripts/build-linux.sh        # scons editor build (headless-capable)
scripts/smoke-headless.sh     # --headless --version + smoke project
```

## Licence ও attribution

TorkEngine-এর নিজস্ব অংশ (patch, branding, scripts, docs) MIT licence-এ,
© 2026 AeonCoreX। ভিত্তি Godot Engine-ও MIT licence-এ —
© 2014-present Godot Engine contributors, © 2007-2014 Juan Linietsky,
Ariel Manzur। বিস্তারিত `LICENSE.md` ও `NOTICE.md`-তে। Godot-এর নাম/logo
এই প্রকল্পের branding নয়; TorkEngine Godot প্রকল্পের সঙ্গে affiliated নয়।
