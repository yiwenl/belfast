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

- Foreground terrain (`z >= window Z`) receives the window's white rectangular area light and still occludes the window, including outside its screen-space outline. A short transition inside the aperture blends into the rear HDR at the crossing; the remaining foreground receives only the area light.
- Rear terrain is HDR-lit only when the camera ray crosses the aperture. Everything outside it stays black.
- The aperture background is white and does not write depth, so rear mountains remain visible over it.
- The aperture is single-sided: it closes when viewed from the -Z side.
- Perspective and orthographic cameras share the same world-space aperture. The default is orthographic, looking from +Z at 12° elevation.

The area light reads the same window position and dimensions, emits toward +Z, and uses the terrain's shared material color, roughness and metallic values. Its intensity defaults to 4; setting it to zero restores the black foreground from stage one. Window visibility and the rear HDR are independent of this intensity.

Lighting uses 4 × 4 samples in projected angle space, weighted by their solid-angle Jacobian, with diffuse/GGX reflection. These samples follow the emitter's angular extent as the terrain approaches the window, avoiding the near-plane loss of light.

**Directional shadows** is on by default. A GPU reduction finds the highest point of the displayed terrain after erosion, and the shadow direction runs from that peak toward the window center. The foreground checks up to 32 height-field positions once per pixel along the reverse direction, with denser sampling near the receiver. The area light still supplies the illumination; only its shadow visibility is replaced. Moving the window, regenerating terrain and switching to the initial terrain all update the direction automatically.

Turn **Directional shadows** off to restore the original area-light shadows: each of the 16 light samples checks up to 32 positions along the finite segment to the window, including the emitter endpoint. This gives approximate soft shadows and prevents submerged light samples from shining through terrain. The directional mode instead produces harder shadows and reduces the maximum foreground shadow checks from 512 to 32 per pixel; this is not an overall frame-rate multiplier. Both modes use height-field ray marching, not a shadow map, and finite sampling can miss thin occluders or show bands. No temporal noise, accumulation or indirect bounces are added.

The foreground/rear transition spans at most 20% of the smaller window dimension and narrows to zero at its edges. It blends the two lighting models in linear RGB before tone mapping so the mountain does not abruptly change brightness at the window plane. Its HDR contribution fades out as light intensity drops from 1 to 0, preserving a black foreground with the light off, and closes with the aperture when viewed from behind. This is an artistic transition, not an indirect-light simulation; the rear HDR rendering is unchanged.

SVG, paper preview, ink layers, mesh contours, the solid base and the old line-layer demo remain removed. PNG capture and height-data JSON export remain.

## Controls

- **Window:** width, height and XYZ position in world units; **Light intensity** (0–20), **Light shadows** (master on/off), and **Directional shadows** (on: directional, off: area-light shadows) control only the foreground area light. All update live without restarting erosion.
- **Mountain range:** original lateral/radial/noise layouts, seed, direction, height, ridge shape, scale and noise. Changes regenerate terrain and reset erosion.
- **Erosion:** pause, stop step, steps per frame, single batch and the original water/sediment controls.
- **Material & HDR:** material color, roughness and metallic apply to both sides. HDR brightness/orientation and **HDR shadows** affect the rear terrain and the short transition at the aperture.
- **Camera:** orbit, elevation, projection, distance/bounds and reset. Drag to orbit, Shift + drag to pan, scroll to zoom.
- **Height map:** initial/current terrain selection and optional channel overlay.
- **Save PNG / Cmd+S / Ctrl+S:** capture the rendered canvas without the controls.
- **Save height data:** export interleaved height, initial height, deposited soil and erosion channels with settings.
- **Status:** simulation steps, FPS and errors. Initialization/rendering errors automatically expand this folder.

The URL carries the seed. `?paused=1` starts before erosion and `?steps=2400` selects the stopping step. With identical settings and hardware the original terrain simulation remains reproducible.

Per request, no tests are added or run for this stage. Validation is limited to build/startup errors; visual assessment belongs to the user.
