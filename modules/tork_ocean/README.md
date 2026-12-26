# tork_ocean — FFT ocean (Rust)

Tessendorf waves, own implementation: Phillips spectrum, dispersion
w(k)=sqrt(g|k|), radix-2 IFFT, choppy displacement, normals.
CPU reference; GPU compute port queued (same math).

Tests: 2 (bounded/moving/deterministic, wind amplitude).
Bench (2026-12-26): 64x64 0.77 ms/frame, 128x128 3.8 ms,
256x256 17.7 ms (CPU; GPU port will cut this).
