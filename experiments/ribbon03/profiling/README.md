# Ribbon 03 optimization log

Device: Apple M2 Pro. Browser: Chrome/WebGPU, foreground tab. Release Wasm build.

These measurements use the defaults at commit `a399999`: flow speed 3, SSAO power 1.5, DOF max blur 8, and no final midtone lift. Later visual-default changes require a fresh baseline before comparing FPS.

Protocol: 1080 × 1920 backing pixels, 3,136 particles, 600 visible/stored history samples, default camera/filament/speed/PCF/SSAO/DOF. Fixed 1/60 s simulation steps in opt-in `?profile=<label>` mode. Warm up 600 frames, then average 1,800 frame intervals as `frames / elapsed seconds`. Pause at the end so results and scene can be inspected. Visibility or size changes invalidate the run. Normal playback retains real elapsed time.

Only one candidate is applied at a time. Retain and commit only when its measured average exceeds the current retained baseline by more than 2 FPS. Failed candidates are reverted. Repeat close or inconsistent measurements before accepting. No unit tests are added or run.

## Candidates

1. Indexed trail geometry: eight unique vertices instead of eighteen per segment, preserving seams and flat segment flags.
2. Constant tube cross-section vectors instead of repeated sine/cosine.
3. Return fully lit before PCF sampling outside the shadow map.
4. Clip invalid trail segments in the vertex shader before geometry/rasterization work.
5. Increase history-advection workgroup size from 64 to 128.
6. Compile-time history length in history and trail indexing.
7. Two-channel RG16Float SSAO target instead of RGBA16Float.
8. Scalar view-depth reconstruction for DOF/composite depth lookups.
9. Precomputed DOF tap kernel, preserving all 32 samples.
10. Fuse DOF and final color grading into one output pass.

These preserve particle count, trail length, render resolution, and all enabled effects. Floating-point equivalence and visual behavior are reviewed per candidate; no speed gain is assumed in advance.

## Results

| Round | Candidate                                             | Average FPS | Change vs retained baseline | Decision         | Commit    |
| ----- | ----------------------------------------------------- | ----------: | --------------------------: | ---------------- | --------- |
| 0     | Original implementation, two runs (49.6893 / 49.5194) |     49.6042 |                           — | Initial baseline | `41f6760` |
| 1     | Indexed trail vertices                                |     84.1381 |                    +34.5339 | KEEP             | `c32cd54` |
| 2     | Constant tube cross-section table                     |     84.1774 |                     +0.0393 | REVERT           | —         |
| 3     | Early shadow-map bounds return                        |     84.4206 |                     +0.2825 | REVERT           | —         |
| 4     | Vertex-stage invalid-segment clipping                 |     83.8668 |                     -0.2713 | REVERT           | —         |
| 5     | History workgroup 128                                 |     84.4817 |                     +0.3436 | REVERT           | —         |
| 6     | Compile-time history indexing                         |     84.5047 |                     +0.3666 | REVERT           | —         |
| 7     | RG16Float SSAO target                                 |     84.0638 |                     -0.0743 | REVERT           | —         |
| 8     | Scalar view depth, two runs (87.7749 / 87.8023)       |     87.7886 |                     +3.6505 | KEEP             | `d1f346a` |
| 9     | Precomputed 32-tap DOF kernel                         |     86.2085 |                     -1.5801 | REVERT           | —         |
| 10    | Fused DOF and final color pass                        |     75.7627 |                    -12.0259 | REVERT           | —         |

## Retained result

Initial baseline: **49.6042 FPS** (two runs combined by total elapsed time). After round 1: **84.1381 FPS**. After round 8: **87.7886 FPS** (two confirmation runs combined), **+38.1844 FPS / +76.98%** versus the original. Rounds 2–7 and 9–10 were reverted; their raw observations remain alongside this log.

The indexed implementation preserves all three tube faces, original triangle order, seam vertices, per-segment flags, and both render passes. Scalar depth reconstruction relies on the current perspective projection; the AO position reconstruction remains unchanged. No particle/history/render-resolution or effect quality reduction was used.

Release Wasm builds and browser WebGPU validation succeeded for every candidate; TypeScript and the final Vite production build also passed. This is a measurement on one Apple M2 Pro/Chrome configuration, not a cross-device performance claim.

## Final cross-check

A later retained-version run measured **85.7993 FPS**, alongside CPU submit time increasing from about **0.08 ms** to **0.31 ms**. This lower observation was kept, not discarded. An interleaved control then measured **83.4605 FPS** for indexed rendering alone, followed by **85.4624 FPS** with scalar depth restored. The two surrounding retained runs combine to **85.6305 FPS**, a **+2.1700 FPS** gain over the interleaved control, still above the requested 2 FPS threshold.

All four measurements of the final implementation combine to a new reference of **86.6961 FPS** over **7,200 measured frame intervals**, versus **49.6042 FPS** originally (**+74.78%**). The round table preserves the baseline used at each decision; `summary.json` records this final aggregate reference. These are observed timings with normal system variability, not a statistical confidence guarantee.

## References

- [AMD: vertex reuse and the graphics pipeline](https://gpuopen.com/learn/mesh_shaders/mesh_shaders-from_vertex_shader_to_mesh_shader/)
- [Apple: optimize Metal compute performance](https://developer.apple.com/videos/play/tech-talks/10580/)
- [WebGPU Fundamentals: timing and throughput caveats](https://webgpufundamentals.org/webgpu/lessons/webgpu-timing.html)
- [NVIDIA GPU Gems: shared-data tiling for particle interactions](https://developer.nvidia.com/gpugems/gpugems3/part-v-physics-simulation/chapter-31-fast-n-body-simulation-cuda)
