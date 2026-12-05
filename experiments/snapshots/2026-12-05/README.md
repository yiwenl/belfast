# Experiment snapshots — 2026-12-05

One browser snapshot for each of the 11 experiments listed in the Cargo and pnpm workspaces, rendered from commit `7b6e0c84e309b9d74fc005f8a7c9eb3b41967f37`.
`infinite_walk` is a leftover local asset directory, and `img_sequence` contains source photographs; neither is a runnable workspace experiment.

## Capture conditions

- Release Wasm, TypeScript checks and Vite builds: `pnpm --filter './experiments/*' --workspace-concurrency=1 run build`.
- Each built `dist/` opened separately in headless Chrome 158.0.8127.108 on macOS, using the Apple Metal 3 WebGPU adapter.
- Browser viewport: 1440 × 900 CSS pixels, device scale factor 1. Experiments retain their own render resolutions and visible controls.
- Default scene and camera settings, except Blocks 1's **Kinetic hands → Tracking** was disabled because the external tracking service was unavailable.
- After network activity settled and any loading indicator disappeared, waited at least 150 animation frames plus five seconds before capturing.
- Existing local point clouds, video, HDR maps and image frames were available. Git-ignored assets must be supplied separately on a fresh checkout, as described in each experiment's README.

These are visual records of running scenes, not deterministic pixel comparison fixtures or performance measurements. Animation timing, seeds and GPU behavior can change the image between runs.

## Validation

All 11 release builds completed and their captured scenes were visually inspected. The workspace Rust tests passed (320 passed, 48 ignored), as did Clippy, both Wasm target checks, the web gallery build/typecheck, package dry run and formatting checks. The 10 additional experiment TypeScript suites passed (81 tests); Courtyard 02's separate suite was excluded per its local instructions. Ribbon 03's stale input-test mock was updated for `mouseMove` and `clearMouse` during this pass.

No uncaught exceptions or WebGPU validation errors remained in the final captures. Diagnostics included missing favicons, an initial unavailable Blocks tracking connection before disabling Tracking, a canceled Forest Walk video request (the video frame rendered), and zero-instance draw warnings while Courtyard 02, Firefly Forest and Particles loaded their assets. External tracking/camera services and ignored native GPU tests were not exercised.

## Gallery

### Beyond

[Experiment](../../beyond/README.md)

![Beyond](beyond.png)

### Blocks 1

[Experiment](../../blocks1/README.md)

![Blocks 1](blocks1.png)

### Courtyard 02

[Experiment](../../courtyard02/README.md)

![Courtyard 02](courtyard02.png)

### Firefly Forest

[Experiment](../../firefly_forest/README.md)

![Firefly Forest](firefly_forest.png)

### Forest Walk

[Experiment](../../forest_walk/README.md)

![Forest Walk](forest_walk.png)

### Image Volume

[Experiment](../../image_volume/README.md)

![Image Volume](image_volume.png)

### Mountain Fold

[Experiment](../../mountain_fold/README.md)

![Mountain Fold](mountain_fold.png)

### Mountain Slice

[Experiment](../../mountain_slice/README.md)

![Mountain Slice](mountain_slice.png)

### Particles

[Experiment](../../particles/README.md)

![Particles](particles.png)

### Ribbon 03

[Experiment](../../ribbon03/README.md)

![Ribbon 03](ribbon03.png)

### Template

[Experiment](../../template/README.md)

![Template](template.png)
