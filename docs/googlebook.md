# Googlebook OS support

TorkEngine officially supports development on Googlebook laptops
running Googlebook OS, and exporting games that run natively on
them. This page records what Googlebook OS is, the two native
development paths, and the honest verification status.

## What Googlebook OS is

Googlebook OS is Google's laptop operating system, first shipped
4 October 2026 on premium laptops from Acer, ASUS, Dell, HP and
Lenovo (Intel Core Ultra, Qualcomm Snapdragon X Elite and MediaTek
chips, 16 GB RAM baseline). Architecturally it is the **Android
technology stack on a native Linux kernel**, combined with desktop
foundations inherited from ChromeOS:

- **Android apps run natively** (full Play Store), not through the
  ARCVM guest layer Chromebooks used.
- A desktop-class Chrome browser.
- A **full Linux environment** in a pKVM-isolated hypervisor, with
  terminal access — development tools run there in a proper Linux
  userland.

Sources: Notebookcheck, "Google's new laptop OS is Android,
ChromeOS and Linux mashed into one" (2026-09-21),
<https://www.notebookcheck.net/Google-s-new-laptop-OS-is-Android-ChromeOS-and-Linux-mashed-into-one.1404958.0.html>;
XDA Developers, "The Googlebook is finally here" (2026-09-21),
<https://www.xda-developers.com/googlebook-is-finally-here-aims-blends-android-chromeos-one-premium-laptop-operating-system>;
LaptopMedia, "Googlebook OS vs ChromeOS" (2026-12-01),
<https://laptopmedia.com/comparisons/googlebook-os-vs-chromeos-what-you-need-to-know/>.

## Development path 1: Linux editor in the Linux environment (recommended)

The full desktop TorkEngine editor runs natively in the Googlebook
Linux environment — same editor, module panel, Hub dock and export
pipeline as on a Linux PC:

- **Intel Googlebooks:** download `torkengine-linux-editor.tar.gz`
  from a release (Linux x64 branded editor), unpack inside the
  Linux environment, run it.
- **Snapdragon / MediaTek Googlebooks:** the Linux arm64 editor is
  built by the `build-linux-arm64` CI workflow
  (`.github/workflows/build-linux-arm64.yml`, artifact
  `torkengine-linux-arm64-editor`) from the same pinned upstream
  and patch layer; `scripts/build-linux-arm64.sh` builds it from
  source.
- Heavy backends: the prebuilt heavy-backend pack is Linux x64
  today, so Intel models get download-and-enable; arm64 models
  build backends from pinned source until an arm64 pack ships.
- Module Hub platforms `googlebook-x86_64` and `googlebook-arm64`
  resolve manifests and pin `tork.lock` for these machines.

## Development path 2: native Android editor app

Because Android is the foundation, the Android editor build runs as
a native app with keyboard/mouse/trackpad. Upstream marks the
Android editor experimental, with known limits (no C#/.NET, no
GDExtension loading in the editor, no exporting APKs from inside
the Android editor). It suits GDScript/daslang project editing;
use path 1 for full export work. The TorkEngine editor plugin
(module panel, ECS inspector, PCG/sequencer/Hub docks) is plain
GDScript and loads in either path.

## Exporting games for Googlebook

A game exported with the **Android (arm64)** preset runs natively
on Googlebook OS as a regular Android app — no emulation layer.
The Mobile renderer tier is the default recommendation for
Googlebook GPUs, exactly as on Android phones; the GPU phone-test
scene holds 60 FPS on a budget phone in the mobile/balanced tiers,
and Googlebook hardware (16 GB RAM, current Intel/Qualcomm iGPUs)
sits well above that floor. Desktop-class exports (Linux x64/arm64)
also run inside the Linux environment for development testing.

## Honest limits

- **Not yet verified on Googlebook hardware.** Support is built on
  the documented architecture (native Android + pKVM Linux), the
  CI-verified Linux x64/arm64 editor builds, and the real-device
  Android proof. First hardware session must confirm: editor GUI
  in the Linux environment (display/GPU acceleration path),
  Android editor input, and exported-game frame rate.
- Linux-environment GPU acceleration for Vulkan editors depends on
  Google's pKVM graphics stack; if it is unavailable on a model,
  the editor still runs with the Compatibility renderer and the
  Android path remains fully native.
- No Googlebook-specific export preset exists upstream; Android
  arm64 is the native preset, which is why Hub platforms are
  named `googlebook-*` for resolution while artifacts stay
  Android/Linux builds.
