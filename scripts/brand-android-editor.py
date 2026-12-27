#!/usr/bin/env python3
"""Overlay TorkEngine branding onto the upstream Android editor resources.

Run after scripts/apply-patches.sh (which already copies branding/splash.png
and branding/app_icon.png into upstream/main/). This replaces the launcher
icon set and splash artwork inside the Android editor/lib modules with the
TorkEngine mark from branding/, so the installed editor app shows the
TorkEngine icon and splash instead of upstream artwork.

Requires Pillow (CI installs it). Exits non-zero if any target is missing,
so a branding regression fails the build instead of shipping silently.
"""
import os
import sys

try:
    from PIL import Image
except ImportError:
    sys.exit("ERROR: Pillow required (pip install pillow)")

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
UP = os.path.join(ROOT, "upstream")
LIB_RES = os.path.join(UP, "platform/android/java/lib/src/main/res")
EDITOR_RES = os.path.join(UP, "platform/android/java/editor/src/main/res")
ICON_SRC = os.path.join(ROOT, "branding", "app_icon.png")
SPLASH_SRC = os.path.join(ROOT, "branding", "splash.png")

# density -> launcher icon px (adaptive foreground/background are 108dp)
DENSITIES = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
ADAPTIVE_SCALE = 2.25  # 108dp canvas vs 48dp legacy icon


def save_webp(img, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.save(path, "WEBP", quality=95)
    print("branded", os.path.relpath(path, ROOT))


def main():
    for p in (ICON_SRC, SPLASH_SRC, LIB_RES, EDITOR_RES):
        if not os.path.exists(p):
            sys.exit(f"ERROR: missing {p} (fetch upstream + apply patches first)")

    icon = Image.open(ICON_SRC).convert("RGBA")
    # Navy tile colour sampled from the icon corner for the adaptive background.
    bg_colour = icon.getpixel((4, 4))

    for density, px in DENSITIES.items():
        mipmap = os.path.join(LIB_RES, f"mipmap-{density}")
        save_webp(icon.resize((px, px), Image.LANCZOS),
                  os.path.join(mipmap, "icon.webp"))
        adaptive = int(px * ADAPTIVE_SCALE)
        background = Image.new("RGBA", (adaptive, adaptive), bg_colour)
        save_webp(background, os.path.join(mipmap, "icon_background.webp"))
        # Foreground: mark inset into the adaptive safe zone (~66%).
        fg = Image.new("RGBA", (adaptive, adaptive), (0, 0, 0, 0))
        inner = int(adaptive * 0.66)
        fg.alpha_composite(icon.resize((inner, inner), Image.LANCZOS),
                           ((adaptive - inner) // 2, (adaptive - inner) // 2))
        save_webp(fg, os.path.join(mipmap, "icon_foreground.webp"))
        # Monochrome (themed icon): white silhouette from icon alpha.
        mono = Image.new("RGBA", (adaptive, adaptive), (255, 255, 255, 0))
        mono.putalpha(fg.split()[3])
        save_webp(mono, os.path.join(mipmap, "icon_monochrome.webp"))
        # Play-window icon in the editor module.
        save_webp(icon.resize((px, px), Image.LANCZOS),
                  os.path.join(EDITOR_RES, f"mipmap-{density}",
                               "ic_play_window.webp"))

    # Splash artwork (lib module drawable).
    splash = Image.open(SPLASH_SRC).convert("RGBA")
    drawable = os.path.join(LIB_RES, "drawable")
    save_webp(splash, os.path.join(drawable, "splash_branding_image.webp"))
    save_webp(icon.resize((512, 512), Image.LANCZOS),
              os.path.join(drawable, "splash_icon.webp"))
    print("ANDROID EDITOR BRANDING OK")


if __name__ == "__main__":
    main()
