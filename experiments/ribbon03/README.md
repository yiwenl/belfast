# Ribbon 03

Ribbon 02's particle trails rebuilt with Belfast's `filament` compute API. Particles spawn on the XZ plane, spiral upward, and leave three-sided tube trails. The render pipeline includes PCF shadows, screen-space ambient occlusion (SSAO), and depth of field (DOF).

## Run

Requires Rust with the `wasm32-unknown-unknown` target, `wasm-pack`, Node, pnpm, and a WebGPU-capable browser on localhost or HTTPS.

```sh
pnpm install
pnpm --dir experiments/ribbon03 dev
```

Open <http://localhost:5184>. Move the mouse over the canvas to stir the fluid. Drag to orbit, Shift + drag or middle drag to pan, and scroll to zoom. Camera controls keep the camera at or above the ground (`y = 0`), including during damped motion. Camera gestures pause mouse injection; release and move again to stir.

Press **Ctrl/Cmd + S** to download the next rendered canvas frame as a JPG at its actual rendering resolution, without the control panel or page overlays.

Press **F** to toggle fullscreen and **H** to hide/show the control panel and FPS meter. These two shortcuts ignore editable fields, modifier chords and held-key repeats; fullscreen requires browser support.

**Canvas size** switches between **Full browser** (the default) and **1080 × 1920** without restarting the simulation. Full browser renders at 1.5× the viewport width and height (subject to GPU texture limits), with CSS filling the browser at 100%. The fixed preset renders at exactly 1080 × 1920 and fits the 9:16 canvas inside the browser without stretching or cropping. When the viewport is taller than it is wide, the fixed canvas aligns left and Tweakpane sits at the top-right; otherwise the canvas is centered. Both modes are independent of `devicePixelRatio`. Profiling starts in the fixed 1080 × 1920 mode for repeatable measurements.

Normal playback shows only the canvas, Tweakpane, and FPS meter. Errors are logged to the browser console.

The Tweakpane panel updates the running scene without reloading:

- **Color preset:** the original palette plus six reference-inspired palettes; selecting a preset randomly picks one of its four colors for the background/floor and reshuffles trail and billboard color assignments, without restarting the simulation.
- **Reshuffle:** redraws the background, trail, and billboard colors within the current palette and weights, without switching presets or resetting particles.
- **Palette weights:** shows the current background and four palette colors as swatches alongside HEX values, and adjusts each trail/billboard color's relative weight (0–100; defaults 10:60:20:10).
- **Lighting:** PCF shadow strength (0–3×, default 1), affecting trails, billboards with Receive shadow enabled, and the floor.
- **Lighting → Voxel occlusion:** enabled by default, with strength 0–3 (default 1.5). Adds soft, broad darkening inside dense trail bundles. Toggle it off to compare with the existing PCF and SSAO; strength 0 also bypasses the voxel work when Debug view is Normal. These controls do not restart the simulation.
- **Lighting → Voxel occlusion → Debug view:** Normal, Density voxels, or Occlusion. Density shows the occupied grid cells as cubes, colored blue → cyan → yellow → red from low to high density. Occlusion shows raw ambient visibility on the trails: white is open, black is occluded. Both debug views bypass PCF, SSAO, DOF, grading and overlays, and keep the voxel data updating even when the effect is disabled or strength is 0. Occlusion displays the field before the strength multiplier, so strength does not change this diagnostic. Switching back to Normal restores the existing appearance settings.
- **Filament:** origin, ring/core radius, updraft, XZ drift, strength, circulation, and lifetime.
- **Mouse fluid 3D:** enable, mouse force, brush radius, flow influence, volume size, cylinder hit radius/height, flow/pressure persistence, pressure steps, vorticity, and a **Clear fluid** button. Ranges and defaults are listed below.
- **Trail:** particle count (128–8,192, default 4,352), newest visible history samples (3–800, default 410), thickness multiplier (0.1–5, default 1), and flow speed multiplier (0.25–8, default 4.7).
- **Billboard particles:** disabled by default, with an independent particle count (128–65,536, default 8,192), size/base radius in world units (0.005–0.2, default 0.035), and flow speed multiplier (0–4, default 1). Billboard speed multiplies the shared **Trail → Flow speed ×**. **Cast shadow** and **Receive shadow** are enabled by default and can be toggled independently. Disabling the layer skips its simulation and rendering.
- **Post-processing:** overall brightness (0.25–2×, default 1.16) and contrast (0–2×, default 1.09), followed by the **DOF**, **SSAO**, and **Film grain** subfolders. Contrast 1 leaves contrast unchanged; lower values soften it and higher values strengthen it. The contrast adjustment shares the existing final pass, without an additional render pass.
- **Post-processing → DOF:** enable, auto focus, manual focus distance (default 28), aperture (default 0.012), and maximum blur (default 5 px). DOF and auto focus are enabled by default. Auto focus casts a ray through the canvas center and uses the nearest hit on the interaction cylinder (side or end caps), converted to camera-space depth. It updates with the camera and hit radius/height, even when mouse fluid is disabled. A miss falls back to the orbital camera target. Turn auto focus off to use the manual focus distance; the disabled field shows that saved manual value, not the live automatic distance.
- **Post-processing → SSAO:** enable, intensity, radius, bias, and power (default 0.85).
- **Post-processing → Film grain:** enabled by default, strength 0–0.3 (default 0.04), and size 1–4 render pixels (default 1.5). Animated monochrome grain is applied in screen space after grading, brightness, and contrast, in the existing final pass. JPG export includes the grain; voxel debug views bypass it along with the other post-processing effects.

Most controls apply immediately. Particle counts apply when you release the slider or finish editing. Billboard count rebuilds only the billboard population and preserves the trails and fluid. Trail particle count rebuilds the trail particles and history and restarts the filament/fluid simulation, while preserving billboard positions. Filament parameters, mouse fluid parameters, flow speed, trail and billboard settings, palette, lighting, camera, and post-processing settings are preserved; the fluid field is cleared.

Folders collapse and the panel scrolls on shorter screens. Values reset when the page reloads.

### Experimental voxel occlusion

Each enabled frame rebuilds a 64×96×64 density grid from the visible trail segments, weighted by segment length and tube cross-section. It uses the same generation and stretched-segment rejection as the trail renderer, so respawn connections do not cast phantom occlusion. Changing particle count, visible trail length or thickness updates the density accordingly.

A compute pass estimates coarse ambient visibility in six directions at multiple distances; the trail shader interpolates that 3D field and applies it to its ambient light. The direct diffuse light, PCF shadows, floor shading, SSAO and DOF retain their existing behavior. This is a soft density-based approximation, not volumetric scattering or an additional directional shadow map.

The grid has 0.5-unit cells and covers X/Z −16…16 and Y −4…44. Occlusion fades at the edges and is absent outside; it does not constrain particle motion. In Normal view, disabling it or setting strength to 0 skips density construction and occlusion compute passes as well as the shader lookup. GPU resources stay allocated so toggling is immediate. Density debug uses a fixed response of `sqrt(1 − exp(−8 × density))` to reveal low-density cells without rescaling each frame, so colors remain comparable as the trails move.

The dev server watches Rust/WGSL in this experiment and `crates/belfast/src`, rebuilds release Wasm, and reloads after successful builds. TypeScript and CSS use Vite hot reload. Restart after Cargo manifest changes.

```sh
pnpm --dir experiments/ribbon03 build
pnpm --dir experiments/ribbon03 preview
pnpm --dir experiments/ribbon03 test
cargo test -p belfast-experiment-ribbon03
cargo test -p belfast-experiment-ribbon03 -- --include-ignored --test-threads=1
```

`build` produces a static site in `dist/`; `preview` serves it on port 4184. The ignored GPU tests need a native GPU adapter and check simulation, respawn boundaries, rendering, pixel readback, and resize under WebGPU validation.

For HTTPS preview on another computer on the same network:

```sh
LAN_HOST=192.168.1.176 pnpm --dir experiments/ribbon03 preview:lan
```

Replace the IP with the development computer's address and open `https://192.168.1.176:5185`. Vite uses a local self-signed development certificate; the receiving browser must trust the certificate and support WebGPU. Rebuild and refresh after changes.

## Anatomy

| File                             | Responsibility                                                                   |
| -------------------------------- | -------------------------------------------------------------------------------- |
| `src/scene.rs`                   | Orbital camera, filament trails, lighting, shadow map, and render orchestration. |
| `src/simulation.rs`              | GPU particle state, XZ spawning, and rising vortex simulation.                   |
| `src/post.rs`                    | SSAO, depth of field, grading, and film grain with size-dependent targets.       |
| `src/browser.rs`                 | Canvas surface, resize, frame timing, and Wasm API.                              |
| `web/main.ts`                    | Startup, frame scheduling, console error reporting, and cleanup.                 |
| `web/controls.ts`                | Live filament, mouse fluid, trail, lighting, and post-processing controls.       |
| `web/input.ts`                   | Pointer and wheel forwarding in CSS pixels.                                      |
| `src/input.rs`, `web/kinetic.ts` | Retained optional skeleton input; no camera or tracker starts automatically.     |
| `src/mouse.rs`                   | Cylinder hit testing and frame-based mouse fluid impulses.                       |
| `tests/gpu.rs`                   | Native rendering and resize validation.                                          |

Rust owns the particle buffers, camera, and render passes. JavaScript forwards input and frame timestamps without reading particle data back to the CPU. `pkg/` and `dist/` are generated outputs.

## Simulation and appearance

The default uses 4,352 particles and displays the newest 410 history samples per particle (800 stored), rendered as three-sided tubes with 408 segments. A 40×64×40 velocity grid samples six 12-vertex filaments over X/Z ±8 and Y −0.5–20; both particle heads and old trail nodes follow this field. Trail nodes move freely without a position clamp, sampling the filament directly outside the cached grid. Particles start on `y=0` and respawn there when their lifetime expires, their horizontal radius exceeds 8, or their height leaves −0.2–20. Generation tags prevent old trails connecting to a new spawn.

An independent population of billboard particles also starts on the XZ plane and follows the same combined filament and mouse-fluid field. These particles keep no trail history. They render as opaque camera-facing discs with depth writes, using the same disc geometry in the shared PCF shadow map so they can cast shadows on trails, other particles, and the floor, and receive shadows from the scene. Colors use the shared palette and weights, chosen by particle index. They participate in SSAO, DOF, and film grain, and receive the trails' voxel occlusion; they do not contribute to the voxel density grid and are hidden in voxel debug views.

The frame order is mouse fluid → filament → combined velocity grid → particles → history advection → 2048² PCF shadow → scene → SSAO → DOF → Fuji LUT and vignette → gentle midtone lift (power 0.92), brightness, and contrast → film grain. Grain shares the final pass and needs no extra texture or render pass. The Fuji lookup comes from `Sketches/experiments/ribbon02/public/assets/lookupFuji.png`, stored as raw RGBA to avoid a runtime decoder. DOF is added for this experiment; ribbon02’s current source did not enable it.

Mouse interaction uses [`belfast::fluid3D`](../../crates/belfast/src/fluid3d/README.md) on a 64³ grid, with 20 pressure iterations, vorticity confinement strength 2, and 0.985 retention per 1/60 second by default. The cubic volume is fixed in world space at `[0, 8, 0]`, initially 24 world units on each side. Pointer rays hit a closed cylinder along the world Y axis, centered at X/Z zero with its bottom at Y zero. Its default radius is 3.5 and height is 20 world units, approximating the main trail volume. The nearest forward intersection with its side or end caps becomes a spherical force injection inside the fluid volume. The fluid's UVW/second velocity is converted into world space and added to the filament flow, affecting particle heads and the whole trail. Existing flow and the hit cylinder stay in world space when the camera rotates.

The **Mouse fluid 3D** folder starts collapsed and exposes these settings:

| Control                   | Range    | Default | Step  |
| ------------------------- | -------- | ------- | ----- |
| Enabled                   | Off / On | On      | —     |
| Mouse force               | 0–40     | 13      | 0.5   |
| Brush radius (UVW)        | 0.01–0.3 | 0.15    | 0.005 |
| Influence ×               | 0–5      | 2.1     | 0.05  |
| Volume size (world units) | 8–80     | 24      | 1     |
| Hit radius (world units)  | 0.5–12   | 3.5     | 0.1   |
| Hit height (world units)  | 1–40     | 20      | 0.5   |
| Flow persistence          | 0–1      | 0.985   | 0.001 |
| Pressure persistence      | 0–1      | 0.985   | 0.001 |
| Pressure steps            | 1–80     | 20      | 1     |
| Vorticity                 | 0–30     | 2       | 0.1   |

Mouse force scales the injected pointer motion; brush radius is a fraction of the volume's side length and sets the spherical brush size. Influence scales how much fluid velocity reaches the particles and trails. Volume size sets the cubic fluid domain's side length. Hit radius and hit height independently resize the pointer cylinder; it is only an interaction surface, not a physical wall or a clamp on trails. Both persistence values are the fraction retained per 1/60 second: higher values last longer. Pressure steps controls solver iterations per simulation step. Vorticity confinement reinforces small swirls lost to numerical smoothing; setting it to zero disables that force.

Turning **Enabled** off immediately stops fluid influence and clears the field. **Clear fluid** clears only the fluid, preserving the particles and filament. Changing volume size also clears the field so existing velocities are not remapped onto a different world-space area. Changing hit radius or height preserves the fluid and resets the pointer baseline. Other mouse fluid parameter changes preserve the current field.

Mouse fluid influence fades near the volume's edges and is zero outside it; trail positions remain unclamped. Rays that miss the cylinder, or hits outside the fluid volume, do not inject fluid. Camera motion alone creates no mouse impulse: both pointer samples are reprojected using the current camera. Leaving the canvas, camera gestures, resize, and particle-count rebuilds reset the pointer baseline; rebuilding particle buffers also resets the fluid. The existing 40×64×40 velocity grid caches the combined filament and 3D fluid flow so most history nodes need only one interpolated field lookup.

Enable **Filament → Debug vortex** to overlay the actual moving vortex rings in different colors. The overlay is drawn after post-processing so the rings stay legible through the particles and depth of field.

**Flow speed ×** scales the filament velocity followed by particle heads and old trail nodes, while the vortex rings retain their own simulation timing. It adds no constant upward motion. Higher lengths increase drawing cost; longer histories also need time to fill after loading.

## Color presets

The supplied six-column poster reference combines warm paper backgrounds, ink-like dark accents, and localized persimmon orange, vermilion, muted blue-green or bronze. These palettes reinterpret those relationships rather than claim exact sampled or historically standardized colors. Every color can now serve as a background or trail color, allowing the contrast relationships to change.

The default is **原色・墨青赭石**, with Color 1 (`#B8A99D`) as the startup background. Each reference-inspired preset follows the corresponding reference column from left to right:

| Preset   | Color 1   | Color 2   | Color 3   | Color 4   |
| -------- | --------- | --------- | --------- | --------- |
| 霜柿丹青 | `#E9DEC4` | `#A7834C` | `#D94D20` | `#342A22` |
| 青瓷遠山 | `#E1E4D2` | `#578A8E` | `#254743` | `#B8A374` |
| 朱砂映雪 | `#EFEDE4` | `#89938B` | `#D63824` | `#302B28` |
| 青綠古銅 | `#3E5147` | `#C2AA70` | `#4C9C87` | `#D97832` |
| 書卷赭紅 | `#DCCDB0` | `#90725B` | `#963A2C` | `#E8D6A7` |
| 宮牆杏影 | `#E9DECE` | `#8A9B7E` | `#C45E43` | `#D4A86D` |

Selecting a preset draws its background/floor color uniformly from all four colors. **Reshuffle**, directly below the preset selector, draws the background from the other three colors and rerolls trail color assignments using the current weights. It guarantees a different background within the current palette and preserves the simulation. The startup background is Color 1 with a fixed trail assignment so fresh profile runs are repeatable. Background selection is independent of trail weights and does not remove the chosen color from the trails.

Each trail uses a pseudo-random value derived from its particle/instance index, shifted by a shared random offset on preset selection or **Reshuffle**, to select from the four colors according to their relative weights. Defaults are 10:60:20:10; weights are normalized automatically, so 1:6:2:1 gives the same distribution. A zero weight excludes that color; all four weights at zero fall back to equal 25% shares. The observed counts approximate these ratios rather than enforcing exact quotas. Every segment of a trail shares the same color, with a small seeded brightness variation; movement, stretching and world-space position do not select its color. Assignments stay fixed between reshuffles unless weights are adjusted. Changing weights recolors trails immediately while keeping their per-index values and shared offset stable. Switching presets or reshuffling preserves weights, and adjusting weights preserves the current background.

These are shader input colors: lighting, shadows, SSAO, Fuji grading and vignette still shape the displayed colors. Palette selection preserves brightness, shadow strength and all other controls. JPG export captures the active palette; the debug vortex overlay retains its diagnostic colors.

## Profiling

Open `http://localhost:5184/?profile=baseline` for the repeatable profiling mode. It uses 1080 × 1920, the current defaults of 4,352 particles and 410 visible history samples (800 stored), the default camera and effects, and a fixed 1/60-second simulation step. After 600 warmup frames it measures 1,800 frame intervals and pauses with JSON results. Average FPS is frames divided by total elapsed time; CPU submission time and six 300-frame batches are included. Keep the page visible and leave controls/camera untouched. Reload for a fresh run; changing visibility or canvas size invalidates a run. Normal playback uses elapsed real time. Historical reports below retain the settings used for their measurements; their FPS values are not baselines for the current captured defaults.

The [optimization log](profiling/README.md) records all ten candidates, acceptance decisions, hardware/measurement conditions, and raw FPS samples.

The [second optimization round](profiling/round-two/README.md) records ten further candidates using the updated visual defaults and the carried 86.6961 FPS acceptance baseline.

For sustained mouse interaction, `?profile=mouse-circle-replay` runs 600 warmup frames, 1,800 frames of a circular pointer path, then 600 recovery frames. `?profile=mouse-idle-control` provides the same timeline without pointer injection. Both report per-phase and 300-frame batch FPS/CPU measurements; manual pointer input is detached during these runs. The [mouse interaction investigation](profiling/mouse-interaction/README.md) records the rendering bottleneck and the early-clipping fix.

The [voxel occlusion comparison](profiling/voxel-occlusion/README.md) records the original grid, a coarser grid and shorter-distance sampling at the earlier 4,096-particle, 600-visible-sample defaults. Both candidates were reverted; the original 64×96×64 grid and 0.5/1/2-unit sampling remain in use.
