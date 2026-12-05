# Ribbon 03 optimization round two

Starting commit: `76b2b40`. Carried acceptance baseline: **86.696119 FPS**, as requested. A candidate must exceed the latest accepted baseline by **more than 2 FPS**; successful candidates update it and receive a separate commit. Only one change is measured at a time.

## Measurement conditions

Apple M2 Pro, Chrome 158/WebGPU, release Wasm, foreground tab, 1080 × 1920 backing pixels, 3,136 particles, 600 trail samples. Current visual defaults: flow speed 4.7, SSAO power 0.85, DOF max blur 3.5, final midtone power 0.92. PCF, SSAO, DOF and all sample counts stay enabled.

Each run warms up 600 frames and measures 1,800 real RAF intervals while advancing the simulation by 1/60 s per frame. Average FPS is total frames / elapsed time. Controls and camera stay untouched. Profiles run in the browser and console output is checked. No unit tests are added or run.

The prior 86.696119 FPS reference used earlier visual defaults. Fresh unchanged-code controls are 82.3132 and 80.5052 FPS, combined by total elapsed time: **81.3992 FPS**. These do not replace the requested acceptance baseline. They document configuration/system differences; the historical reference alone is not evidence of causal improvement. Near-threshold gains will be repeated and compared with a current-settings control.

## Ten candidates

1. Trim shadow vertex outputs to position and the discard flag.
2. Replace history modulo with one conditional subtraction.
3. Compare squared segment length instead of calculating distances.
4. Interpolate light-space coordinates from vertices instead of projecting per fragment.
5. Change only velocity-field workgroup size from 64 to 256.
6. Skip DOF color reads for samples with zero weight.
7. Use the perspective projection's sparse coefficients for SSAO position reconstruction.
8. Reuse depth reads between SSAO checks and position reconstruction.
9. Rotate eight constant SSAO directions with one sine/cosine pair.
10. Compute each history node's tangent frame once and share it between both render passes.

## Results

| Round | Candidate                            | Average FPS | Change vs carried baseline | Decision |
| ----- | ------------------------------------ | ----------: | -------------------------: | -------- |
| 1     | Trim shadow vertex outputs           |     84.0313 |                    -2.6649 | REVERT   |
| 2     | Conditional history wrap             |     84.8556 |                    -1.8405 | REVERT   |
| 3     | Squared segment length               |     85.4583 |                    -1.2378 | REVERT   |
| 4     | Interpolated light-space coordinates |     77.2509 |                    -9.4452 | REVERT   |
| 5     | Velocity-field workgroup 256         |     85.3943 |                    -1.3019 | REVERT   |
| 6     | Skip zero-weight DOF color samples   |     83.4612 |                    -3.2349 | REVERT   |
| 7     | Sparse SSAO position reconstruction  |     84.6895 |                    -2.0066 | REVERT   |
| 8     | Reuse SSAO depth reads               |     85.8250 |                    -0.8711 | REVERT   |
| 9     | Shared SSAO direction rotation       |     85.1056 |                    -1.5905 | REVERT   |
| 10    | Compute tangent-frame cache          |     79.6608 |                    -7.0353 | REVERT   |

No candidate exceeded **88.696119 FPS**, so all ten were reverted and no optimization code was committed. The accepted reference remains **86.696119 FPS**; it is the carried historical reference, not a new measurement of today's visual defaults.

The final unchanged-code control measured **84.8552 FPS**. The three unchanged-code controls span **80.5052–84.8552 FPS** (82.5195 FPS combined by elapsed time). This variation is why gains relative to the first control alone are not treated as proof of improvement. The best candidate observation, depth-read reuse at 85.8250 FPS, is only 0.9698 FPS above the final unchanged-code control.

The extra light-coordinate varying and tangent-frame cache were slower observations. Extra interpolation/storage traffic may offset their saved arithmetic, but these frame-level profiles do not identify a GPU bottleneck. The cache would add 60,211,200 bytes at the default particle count, so reverting also removes that cost.

## Verification

Each candidate completed a release Wasm build and a browser profile with no console warnings/errors. Final source files under `src/` and `web/` match `76b2b40`; the added cache shader was removed. The restored version completed its release Wasm build and browser control profile. TypeScript and Vite production build passed. No unit tests were added or run. Normal interactive playback was restored.

All raw observations are stored in the adjacent JSON files. There are 18,000 measured candidate intervals and 5,400 control intervals; no observation was discarded.
