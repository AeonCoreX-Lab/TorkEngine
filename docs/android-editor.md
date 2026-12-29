# TorkEngine Android editor

TorkEngine ships an official Android editor app, built from the same pinned
upstream and patch layer as the desktop editor. It is the full editor —
scene tree, inspector, script editor, and the Tork editor plugin docks —
running natively on Android phones, tablets, and Googlebook OS devices
(see [googlebook.md](googlebook.md)).

## Branding and Tork UI

The Android editor is branded as TorkEngine, not as the upstream editor:

- App name **TorkEngine** and application id
  `org.aeoncorex.torkengine.editor`, so it installs side by side with any
  upstream editor build (`patches/0003-android-editor-branding.patch`).
- Launcher icon (legacy, adaptive foreground/background, and monochrome
  themed icon), play-window icon, and splash artwork are generated from
  `branding/app_icon.png` and `branding/splash.png` by
  `scripts/brand-android-editor.py` at build time. The script fails the
  build if a target resource is missing, so upstream artwork cannot ship
  silently.
- The in-editor splash and logo come from the same `branding/` overlay the
  desktop editor uses (`scripts/apply-patches.sh`).
- **Tork theme by default:** the editor's default colour preset is
  **Tork** — dark navy surfaces with the orange torque-arc accent from
  `branding/logo.svg` (`patches/0004-tork-editor-theme-and-plugin.patch`).
  It is a normal editor colour preset: pick another preset in Editor
  Settings and it stays picked.
- **Tork plugin docks built in:** the Tork editor plugin (Tork Modules
  panel, Tork ECS inspector, Tork PCG canvas, Tork Sequencer, Tork Hub,
  Tork Terrain sculpt/paint, Tork Render settings)
  is embedded in the editor binary at build time
  (`scripts/embed-editor-plugin.py`). The first time a project is opened,
  the editor installs it into the project's `addons/tork_editor/` and
  enables it, so the docks appear without a manual copy step — on
  Android and desktop alike. This happens once per project (recorded by
  the project setting `tork/editor/plugin_auto_installed`); deleting
  `addons/tork_editor/` afterwards is respected and it is not silently
  reinstalled. The plugin itself is documented in
  `editor/tork_editor_plugin/README.md`.

## Getting it

- **Release builds:** attached to GitHub Releases when a release is cut
  (see [releasing.md](releasing.md)).
- **CI artifact:** run the `build-android-editor` workflow
  (`.github/workflows/build-android-editor.yml`, manual dispatch) and
  download the `torkengine-android-editor` artifact. It contains the
  arm64 + x86_64 editor APK.
- **Local build:**

  ```sh
  scripts/fetch-upstream.sh   # pinned upstream -> upstream/
  scripts/apply-patches.sh    # patch layer + branding overlay
  scripts/build-android-editor.sh
  ```

  Prerequisites: JDK 17, Android SDK with `ANDROID_HOME` set (the NDK
  version pinned by upstream is installed on demand), SCons, and
  Python 3 with Pillow. Output: APK under `upstream/bin/android_editor_builds/`.

Install with `adb install -r <editor>.apk`, or copy the APK to the
device and open it (allow installs from that source when Android asks).

## Honest limits

- The Android editor inherits upstream's Android-editor limits: it is
  experimental upstream, C#/.NET is not available in it, GDExtension
  native libraries do not load in the editor process, and exporting a
  game from inside the Android editor is not supported — export from the
  desktop editor or CI. GDScript and daslang projects edit and run
  in-editor.
- CI/release APKs are debug-signed until a release keystore is configured;
  a debug-signed APK installs fine for development but is not a store
  build.
- A keyboard and mouse (or a large tablet/Googlebook screen) are strongly
  recommended; the editor UI is the desktop layout (kept deliberately —
  it is professional and familiar, and Godot plugin compatibility depends
  on it), touch-first layout work is queued.
- The branded APK is CI-built; a full human editing session on a phone,
  including the Tork docks and theme on a real device, is still to be
  verified and recorded here.
