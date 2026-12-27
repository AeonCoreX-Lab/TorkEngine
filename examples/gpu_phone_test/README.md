# TorkEngine GPU phone test

Playable slice scene with every TorkEngine GPU compute pass enabled
(Hi-Z, foliage bend, particle integrate, ocean FFT, deform, GI,
postfx, FSR upscale) and an FPS / frame-time counter, for real-device
GPU verification on Android.

Move with the on-screen buttons, JUMP, collect 5 orbs. Watch the FPS
counter: it reports live FPS plus average and worst frame time over
the last 120 frames.

The harness script (`tork_gpu_harness.gd`) and `shaders/` are copied
in from the repo `gpu/` directory at build time by the
`gpu-phone-android` workflow, so the APK always tests the current
engine passes. To run locally, copy `gpu/tork_gpu_harness.gd` and
`gpu/shaders/` into this folder first, then open with a Forward+
or Mobile (Vulkan) build. Android exports use the Mobile
renderer; desktop keeps Forward+, so the same scene compares
both. The HUD prints the active renderer.

Honest limits: the FSR shader pass is the default upscale in this
APK; FSR SDK temporal dispatch needs the branded engine build
(patch 0002) and is not in the stock-template export. XeSS and FleX
are never defaults. Default physics is Jolt; one renderer
(Godot RenderingDevice).
