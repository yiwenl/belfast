# Beyond

Belfast / Rust / WebGPU mountain-and-window experiment, based on Mountain Fold.

## Run

```sh
pnpm --dir experiments/beyond dev
```

Open <http://localhost:5188>. Rust/WGSL edits rebuild Wasm and reload the page; TypeScript/CSS use Vite hot reload. `pnpm --dir experiments/beyond build` produces `dist/`. WebGPU requires a supported browser on localhost or HTTPS.

## Mountain and window lighting

The original seeded 512 × 512 height field, mountain layouts, noise and hydraulic erosion are unchanged. A single terrain mesh spans 12 world units. The initial ridge direction is −145° so the range crosses the window plane with its lower end toward the default camera (+Z).

The default lateral range uses height 2.8, ridge width 0.5, scale 1, rounding 0.12, three branch levels, surface noise 0.095 and noise floor 0.1. The default seed is `oo5LHunWmoo38jN9U9xxhSXT4fqVj62cmvqB7SrLUMYTjzLEMnD`; a seed in the URL takes precedence.

The window is an upright XY rectangle: width along X, height along Y, fixed normal toward +Z. Its default center is (0, 1.5, 0), width 3.6 and height 2.2. Width, height and position update live without regenerating the terrain.

- Foreground terrain (`z >= window Z`) receives the window's white rectangular area light and still occludes the window, including outside its screen-space outline. A short transition inside the aperture blends into the rear HDR at the crossing; the remaining foreground receives only the area light.
- Rear terrain is HDR-lit only when the camera ray crosses the aperture. Everything outside it stays black.
- The aperture background is white and does not write depth, so rear mountains remain visible over it.
- The aperture is single-sided: it closes when viewed from the -Z side.
- Perspective and orthographic cameras share the same world-space aperture. The default is orthographic, looking from +Z at 12° elevation, with distance 28 and vertical bounds ±7.2. Reset camera restores this wider framing.
- Terrain back faces are culled in the color and depth passes. Camera elevation is limited to 0° or above for both pointer dragging and panel controls, including after a camera reset.

The area light reads the same window position and dimensions, emits toward +Z, and uses the terrain's shared material color, roughness and metallic values. Its intensity defaults to 4; setting it to zero restores the black foreground from stage one. Window visibility and the rear HDR are independent of this intensity.

Lighting uses 4 × 4 samples in projected angle space, weighted by their solid-angle Jacobian, with diffuse/GGX reflection. These samples follow the emitter's angular extent as the terrain approaches the window, avoiding the near-plane loss of light.

**Noise height map** adds actual height displacement after erosion. A fixed-seed 64 × 64 signed noise texture repeats over the terrain's XZ UVs with linear filtering. It starts enabled at intensity 0.011 world units and UV scale 8; higher UV scale makes the bumps smaller. Disabling it or setting intensity to zero restores the original terrain height without restarting erosion. The existing normal map remains independently available and disabled by default.

A GPU pass prepares a separate display height field only when erosion, terrain reset or the noise controls change. Mesh positions, surface normals, all shadow modes, the directional-light peak, the height-map overlay and height-data export share this field. Noise is sampled once per terrain vertex during that update, not during each shadow-ray step. The hydraulic simulation keeps its original height field, so this detail does not accumulate or change the erosion result. Both current and initial display heights receive the same displacement; soil and erosion channels remain unchanged.

The mesh remains 512 × 512, with no tessellation. UV scale ranges from 2 to 8; near 8 the noise reaches the terrain's vertex spacing and can lose fine detail. Fine cast shadows remain limited by the existing shadow-ray spacing and bias.

**Normal map** adds fixed random pixel normals to both the foreground area lighting and rear HDR, including the transition at the window. A 128 × 128 texture is generated once from a fixed seed, stores signed tangent-space normals in linear `Rgba16Float`, and repeats in terrain XZ coordinates. Each texel tilts the existing surface normal; it does not displace the terrain or add micro-shadow rays. It starts disabled, with intensity 0 and UV scale 2. UV scale controls repetitions across the terrain's 0–1 UV range: higher values make grains smaller. Setting intensity to zero or disabling the toggle restores the original shading normal. HDR shadows also start disabled.

Grains retain crisp texel boundaries nearby and fade out as the screen footprint grows from 0.5 to 1.5 grains per pixel, reducing distant shimmer without temporal accumulation. Shadow-ray offsets, the half-resolution shadow normals and edge-aware reconstruction all keep the original terrain normal. Larger strengths can exaggerate facets, and the XZ projection stretches grains along steep slopes.

**Fast area shadows** is on by default, with **Directional shadows** off. It traces eight shadow rays (4 × 2 angular samples, up to 32 height-field steps each) at half the canvas width and height. Depth passes at both resolutions exclude hidden terrain before expensive shading. The eight visibility results and surface normals are stored separately from the lighting; four neighboring shadow pixels are combined using depth and normal agreement at full resolution. The original 16 light samples remain, each sharing a shadow result with one neighboring row.

Where a thin silhouette has no compatible half-resolution sample, the shader computes eight shadow rays locally instead of borrowing shadows across an unrelated surface. This keeps the terrain outline at full resolution. The half-resolution pass has roughly one eighth of the original maximum shadow checks for the same visible area, before depth passes, reconstruction and edge fallbacks; overall FPS gains depend on the view. The eight-sample approximation and lower shadow resolution can still soften small shadow details or show bands.

Turn **Fast area shadows** off to compare with the original 16-sample, full-resolution area shadows without regenerating the terrain. **Light shadows** remains the master switch. Selecting **Directional shadows** disables the fast-area control and skips its passes; switching back restores the chosen area-shadow quality.

**Directional shadows** uses a GPU reduction to find the highest point of the displayed terrain after erosion, and its shadow direction runs from that peak toward the window center. The foreground checks up to 32 height-field positions once per pixel along the reverse direction, with denser sampling near the receiver. The area light still supplies the illumination; only its shadow visibility is replaced. Moving the window, regenerating terrain and switching to the initial terrain all update the direction automatically.

With both quality toggles off, each of the 16 light samples checks up to 32 positions along the finite segment to the window, including the emitter endpoint. This gives approximate soft shadows and prevents submerged light samples from shining through terrain. The directional mode instead produces harder shadows and reduces the maximum foreground shadow checks from 512 to 32 per pixel; this is not an overall frame-rate multiplier. All modes use height-field ray marching, not a shadow map, and finite sampling can miss thin occluders or show bands. No temporal noise, accumulation or indirect bounces are added.

The foreground/rear transition spans at most 20% of the smaller window dimension and narrows to zero at its edges. It blends the two lighting models in linear RGB before tone mapping so the mountain does not abruptly change brightness at the window plane. Its HDR contribution fades out as light intensity drops from 1 to 0, preserving a black foreground with the light off, and closes with the aperture when viewed from behind. This is an artistic transition, not an indirect-light simulation; the rear HDR rendering is unchanged.

SVG, paper preview, ink layers, mesh contours, the solid base and the old line-layer demo remain removed. PNG capture and height-data JSON export remain.

## Controls

- **Window:** width, height and XYZ position in world units; **Light intensity** (0–20), **Light shadows** (master on/off), **Fast area shadows** (on: eight samples at half resolution; off: original 16 samples at full resolution), and **Directional shadows** (on: directional, off: area-light shadows). All update live without restarting erosion.
- **Mountain range:** original lateral/radial/noise layouts, seed, direction, height, ridge shape, scale and noise. Changes regenerate terrain and reset erosion.
- **Erosion:** pause, stop step, steps per frame, single batch and the original water/sediment controls.
- **Noise height map:** **Enabled**, **Intensity** (0–0.02 world units) and **UV scale** (2–8) adjust actual terrain displacement live without resetting erosion.
- **Material & HDR:** material color, roughness and metallic apply to both sides. **Normal map → Enabled**, **Intensity** (0–1) and **UV scale** (0.1–16) update the surface detail live. HDR brightness/orientation and **HDR shadows** affect the rear terrain and the short transition at the aperture.
- **Camera:** orbit, elevation (minimum 0°), projection, distance/bounds and reset. Drag to orbit, Shift + drag to pan, scroll to zoom.
- **Height map:** initial/current terrain selection and optional channel overlay.
- **Save PNG / Cmd+S / Ctrl+S:** capture the rendered canvas without the controls.
- **Save height data:** export interleaved displayed height, displayed initial height, deposited soil and erosion channels with settings. The first two channels include the active noise height detail.
- **Status:** simulation steps, FPS and errors. Initialization/rendering errors automatically expand this folder.

The URL carries the seed. `?paused=1` starts before erosion and `?steps=2400` selects the stopping step. With identical settings and hardware the original terrain simulation remains reproducible.

Per request, no tests are added or run for this stage. Validation is limited to build/startup errors; visual assessment belongs to the user.
