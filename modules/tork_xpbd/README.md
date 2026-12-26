# tork_xpbd — XPBD solver (Rust)

Own implementation of Extended Position Based Dynamics
(Macklin, Müller, Chentanez 2016; small-steps substeps,
Macklin et al. 2019). Compliance-based stiffness is independent
of iteration count and timestep, unlike classic PBD.

Bodies: rope, cable (stretchy), chain (rigid), flag/cloth grid
(pinned top row, structural+shear+bending), soft-body box
(3D lattice). Ground-plane collision with friction. Positions
are plain data — render/sync however the game needs.

Godot comparison, honestly: Godot has no rope/cable/chain
solver, and SoftBody3D is a fixed node type. This module is a
general particle/constraint solver. No "faster than
SoftBody3D" claim is made until measured head-to-head in the
same scene; the numbers below are this module alone.

Tests: 5 (rope hang/length, cable vs chain stretch, flag pins,
soft box ground settle, determinism).
Bench (2026-12-26, CPU, 20 substeps, 60 Hz steps):
- rope 201 particles / 399 constraints: 0.29 ms/step
- flag 32x32 (1024 particles / 5826 constraints): 3.66 ms/step
  (large cloth wants more substeps or GPU; max constraint
  error 0.29 m at this size with default settings — recorded,
  not hidden)
- soft box 6^3 (216 particles / 1440 constraints): 0.89 ms/step

Queued: mesh/SDF collision, self-collision, GPU compute port,
Godot node wrapper (MultiMesh/ArrayMesh sync).
