# Voxel occlusion: grid resolution versus sampling distance

Measured on 2026-12-02 with Ribbon 03 source based on `09a571e` plus the then-uncommitted voxel debug, 8,192-particle ceiling and 800 stored history samples. This comparison predates the later captured control defaults and is separate from the earlier optimization FPS baseline.

## Conditions

Chrome 158 on macOS, WebGPU, release Wasm, foreground tab, 1080 × 1920 backing pixels, 4,096 particles, 600 visible trail samples, 800 stored samples, thickness 1, voxel strength 1 and Normal debug view. The camera, PCF shadows, SSAO, DOF and color grading retained their defaults at the time: 朱砂映雪 with Color 3 as background, brightness 1, contrast 1, DOF aperture 0.022 and maximum blur 3.5 px. No mouse or control interaction occurred during measurements.

The later [captured defaults](../../README.md#simulation-and-appearance) use 4,352 particles, 410 visible samples and different appearance settings. Those changes are not included in the results below; reproducing this comparison requires the settings above.

The existing `?profile=` harness advances the simulation by 1/60 s per frame, warms up 600 frames and measures 1,800 real RAF intervals. Each condition ran twice, in this order: baseline → coarse → near → near → coarse → baseline. Each run starts a fresh scene. The fixed simulation sequence also allows comparison of the final paused images.

All three production builds were prepared before measurement and served as static files from one local server. No compilation occurred during a profile. All six runs completed without invalidation or browser console errors. Average FPS below is total measured frames divided by total measured time, rather than the arithmetic average of the two FPS values. Each condition contains 3,600 measured intervals; 10,800 overall.

## Variants

| Variant   | Grid         | Cell width | World-space sample distances |
| --------- | ------------ | ---------- | ---------------------------- |
| Original  | 64 × 96 × 64 | 0.5        | 0.5, 1, 2                    |
| Coarse    | 32 × 48 × 32 | 1          | 0.5, 1, 2                    |
| Near only | 64 × 96 × 64 | 0.5        | 0.5, 1                       |

All grids cover X/Z −16…16 and Y −4…44. Directions remain the six coordinate axes. Trail splatting, volume normalization, visibility texture format, strength and shading integration stay unchanged.

For the coarse grid, simply keeping offsets 1/2/4 would change the sampled world distances to 1/2/4. Instead the comparison retains the original physical distances and attenuation weights. The 0.5-unit sample interpolates the center cell and the adjacent cell equally:

```wgsl
let center_density = density_at(cell); // once before the six-direction loop
let near_density = density_at(cell + direction);
let half_density = 0.5 * (center_density + near_density);
let density = half_density + 2.0 * near_density
    + 4.0 * density_at(cell + direction * 2);
visibility += exp(-density);
```

This necessarily includes part of the center cell at subvoxel distance; it is a quality difference from the original grid, which has no center-cell tap. The coarse candidate is not an identical-output optimization.

For near-only sampling, only the `4.0 * density_at(cell + direction * 4)` term is removed from the original shader. The remaining weights and exponent factor are unchanged; there is no brightness compensation.

## Results

| Variant   | Run 1 FPS | Run 2 FPS | Combined FPS | Mean frame ms | Change from original |
| --------- | --------: | --------: | -----------: | ------------: | -------------------: |
| Original  |     53.61 |     53.52 |        53.57 |         18.67 |                    — |
| Coarse    |     50.16 |     50.24 |        50.20 |         19.92 |   −3.36 FPS / −6.28% |
| Near only |     53.33 |     53.02 |        53.17 |         18.81 |   −0.39 FPS / −0.74% |

Near-only is 2.97 FPS faster than the coarse candidate, but it does not demonstrate an improvement over the original. Its 0.39 FPS difference from the original is too small to treat as a useful performance change. The two original runs differ by only 0.09 FPS; the coarse slowdown repeats in both directions of the sequence.

Per-run p95 frame intervals are about 49.8–50.4 ms across all conditions. Mean CPU submission stays around 0.21–0.23 ms. These are end-to-end RAF measurements, not isolated GPU-pass timestamps; they do not identify which pass consumes the saved or additional GPU time. Two repetitions on one browser/device are not a statistical characterization across hardware or workloads.

## Interpretation and visual tradeoffs

- Coarse resolution reduces voxel count eightfold, but every visible trail segment still participates in density construction. Larger cells can concentrate atomic updates into fewer addresses, while the eight-segment batching can merge more updates. Which effect dominates is workload-dependent. Increased contention is a plausible explanation for the observed slowdown, not a confirmed GPU timing result.
- Near-only sampling removes one third of the directional density reads in the visibility resolve. It leaves trail splatting, history advection, shadows, geometry and post-processing intact. A cheaper resolve alone therefore need not produce a measurable frame-rate improvement.
- At the final paused simulation frame, the normal rendered images remain broadly similar. Coarse density represents less spatial detail and interpolates a center-cell contribution. Near-only removes distant occlusion, mathematically reducing or preserving darkening for the same density field. Neither is an equal-quality substitute by definition.

For the measured default scene, keep the original voxel configuration. Neither candidate demonstrated a performance gain that justifies its change in shading. Isolating GPU timings for density splat and visibility resolve would be needed to confirm the bottleneck before choosing the next optimization.

## Artifacts and restoration

All six raw observations, including six 300-frame FPS batches per run, are in [summary.json](summary.json). Candidate edits are preserved as [coarse.patch](coarse.patch) and [near.patch](near.patch); apply each independently to the measured source state.

The temporary variants were reverted. Immediately after that restoration, `src/voxel_occlusion.rs` and `src/voxel-occlusion.wgsl` matched their pre-comparison SHA-256 hashes. These record the measured source state, before the later default-strength change:

```text
d14d573b18c7f8eeb1aa713ee8c614afea0ffbd031a5e0a2a0f4864248b0a170  voxel_occlusion.rs
7e2d78ba244cf2ddb08e3064fac9d37fe2df1c2f0f4792f010ccc6514638db67  voxel-occlusion.wgsl
```

At the end of the comparison, the original settings were rebuilt for normal localhost and LAN previews. No unit tests were written or run, and the comparison itself made no commit. The subsequent defaults update retains the original grid and sampling configuration; these results and candidate patches remain unchanged as historical records.
