# Beyond

Belfast / Rust / WebGPU mountain-and-window experiment, based on Mountain Fold.

## Run

```sh
pnpm --dir experiments/beyond dev
```

Open <http://localhost:5188>. Rust/WGSL edits rebuild Wasm and reload the page; TypeScript/CSS use Vite hot reload. `pnpm --dir experiments/beyond build` produces `dist/`. WebGPU requires a supported browser on localhost or HTTPS.

## Mountain and window lighting

The original seeded 512 × 512 height field, mountain layouts, noise and hydraulic erosion are unchanged. A single terrain mesh spans 12 world units. The initial ridge direction is −145° so the range crosses the window plane with its lower end toward the default camera (+Z).

The window is an upright XY rectangle: width along X, height along Y, fixed normal toward +Z. Its default center is (0, 1.5, 0), width 3.6 and height 2.2. Width, height and position update live without regenerating the terrain.

- Foreground terrain (`z > window Z`) receives only the window's white rectangular area light and still occludes the window. It receives no HDR lighting, including outside the window's screen-space outline.
- Rear terrain is HDR-lit only when the camera ray crosses the aperture. Everything outside it stays black.
- The aperture background is white and does not write depth, so rear mountains remain visible over it.
- The aperture is single-sided: it closes when viewed from the -Z side.
- Perspective and orthographic cameras share the same world-space aperture. The default is orthographic, looking from +Z at 12° elevation.

The area light reads the same window position and dimensions, emits toward +Z, and uses the terrain's shared material color, roughness and metallic values. Its intensity defaults to 4; setting it to zero restores the black foreground from stage one. Window visibility and the rear HDR are independent of this intensity.

Lighting uses 4 × 4 fixed area samples with diffuse/GGX reflection and distance/angle weighting. Each light sample checks up to 32 height-field positions along the finite segment from the terrain to the window, including the emitter endpoint. This gives approximate soft shadows and prevents submerged light samples from shining through terrain when shadows are enabled. These fixed sample budgets can show bands, bright spots close to the window or miss thin occluders; no temporal noise, accumulation or indirect bounces are added. The existing rear HDR lighting is unchanged.

SVG, paper preview, ink layers, mesh contours, the solid base and the old line-layer demo remain removed. PNG capture and height-data JSON export remain.

## Controls

- **Window:** width, height and XYZ position in world units; **Light intensity** (0–20) and **Light shadows** control only the foreground area light. All update live without restarting erosion.
- **Mountain range:** original lateral/radial/noise layouts, seed, direction, height, ridge shape, scale and noise. Changes regenerate terrain and reset erosion.
- **Erosion:** pause, stop step, steps per frame, single batch and the original water/sediment controls.
- **Material & HDR:** material color, roughness and metallic apply to both sides. HDR brightness/orientation and **HDR shadows** affect only rear terrain visible through the window.
- **Camera:** orbit, elevation, projection, distance/bounds and reset. Drag to orbit, Shift + drag to pan, scroll to zoom.
- **Height map:** initial/current terrain selection and optional channel overlay.
- **Save PNG / Cmd+S / Ctrl+S:** capture the rendered canvas without the controls.
- **Save height data:** export interleaved height, initial height, deposited soil and erosion channels with settings.
- **Status:** simulation steps, FPS and errors. Initialization/rendering errors automatically expand this folder.

The URL carries the seed. `?paused=1` starts before erosion and `?steps=2400` selects the stopping step. With identical settings and hardware the original terrain simulation remains reproducible.

Per request, no tests are added or run for this stage. Validation is limited to build/startup errors; visual assessment belongs to the user.
