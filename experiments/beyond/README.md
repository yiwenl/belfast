# Beyond

Belfast / Rust / WebGPU mountain-and-window experiment, based on Mountain Fold.

## Run

```sh
pnpm --dir experiments/beyond dev
```

Open <http://localhost:5188>. Rust/WGSL edits rebuild Wasm and reload the page; TypeScript/CSS use Vite hot reload. `pnpm --dir experiments/beyond build` produces `dist/`. WebGPU requires a supported browser on localhost or HTTPS.

For local camera tracking, place `digit` and `kinetic` next to `belfast`. Run `npm ci` in each tracker checkout to build its package, then run `pnpm install` in `belfast`. Selecting a local camera mode loads its tracking model on demand.

### Preview on the same Wi-Fi

```sh
pnpm --dir experiments/beyond preview:lan
```

Open the printed HTTPS Network URL on port 5189 in a WebGPU-capable browser on the same Wi-Fi. On a Mac, the computer's Bonjour name also works on networks that support it. This serves the release build and forwards Kinetic Station through the same origin. Both local tracking modes use the camera on the device viewing the page.

The receiving device may need to trust the development certificate for WebGPU and camera access. To use a certificate for a specific Wi-Fi IP or hostname, place the certificate (`cert.pem`) and its private key (`key.pem`) in `experiments/beyond/node_modules/.cache/beyond-lan/` before starting the preview. Otherwise Vite generates a self-signed certificate for the computer's hostname. To listen on a single interface, set `LAN_HOST` to its Wi-Fi IPv4 address when running the command.

## Mountain and window lighting

The original seeded 512 × 512 height field, mountain layouts, noise and hydraulic erosion are unchanged. A single terrain mesh spans 12 world units. The initial ridge direction is −145° so the range crosses the window plane with its lower end toward the default camera (+Z).

The default lateral range uses height 2.8, ridge width 0.5, scale 1, rounding 0, three branch levels, surface noise 0.095 and noise floor 0.1. The default seed is `ooLT9ffAjkgzX26XDcxW38S9Q8nxjFEUatfVnL7LW7mu3qYeC9w`; a seed in the URL takes precedence.

The window lies on the XY plane and faces +Z. Its default rectangle is centered at (0, 1.5, 0), with width 5 and height 3.5. In **Local camera - Digit**, four fingertips define a convex quadrilateral on the same plane. Moving the window or its corners updates the scene without regenerating the terrain.

- Foreground terrain (`z >= window Z`) receives the window's white area light and still occludes the window, including outside its screen-space outline. A short transition inside the aperture blends into the rear HDR at the crossing.
- Rear terrain is HDR-lit only when the camera ray crosses the aperture. Everything outside it stays black.
- The aperture background is white and does not write depth, so rear mountains remain visible over it.
- The aperture is single-sided: it closes when viewed from the -Z side.
- Perspective and orthographic cameras share the same world-space aperture. The default is orthographic, with orbit 4.3375° from +Z, elevation 7.0488°, distance 28 and vertical bounds ±7.2. Reset camera restores this framing.
- Terrain back faces are culled in the color and depth passes. Camera elevation is limited to 0° or above, and orbit around Y stays within ±75° of the front (+Z). Both limits apply to pointer dragging and panel controls, including after a camera reset. Bounded yaw clamps the drag target before angle wrapping and keeps damping within the allowed interval.
- Four side walls follow the displayed terrain's boundary, including erosion and noise height detail, and extend down beyond the camera's visible range. Each frame, the closed bottom is placed at least one world unit below the lowest corner of the camera frustum, so a taller window cannot reveal a lower edge. This follows orbit, pan and zoom in both projection modes. The base writes depth and outputs opaque pure black, bypassing area lighting, HDR and the window transition. It also occludes the full- and half-resolution depth passes without supplying shadow samples for the terrain.

The area light emits from the visible opening toward +Z and uses the terrain's shared material color, roughness and metallic values. Its intensity defaults to 8.3. Setting it to zero restores the black foreground from stage one. Window visibility and the rear HDR are independent of this intensity.

Lighting uses 4 × 4 samples in projected angle space, weighted by their solid-angle Jacobian, with diffuse/GGX reflection. These samples follow the emitter's angular extent as the terrain approaches the window, avoiding the near-plane loss of light.

**Noise height map** adds actual height displacement after erosion. A fixed-seed 1024 × 1024 signed noise texture combines two periodic value-noise layers: 85% smooth variation on a 16 × 16 lattice and 15% finer variation on a 32 × 32 lattice. Quintic interpolation smooths the transitions between lattice values, and wrapped coordinates keep repeated tiles seamless. The texture is generated once at initialization and repeats over the terrain's XZ UVs with linear filtering at LOD 0. It starts enabled at intensity 0.018 world units and UV scale 2; higher UV scale makes the bumps smaller. Disabling it or setting intensity to zero restores the original terrain height without restarting erosion.

A GPU pass prepares a separate display height field only when erosion, terrain reset or the noise controls change. Mesh positions, surface normals, area-light and HDR shadows, the height-map overlay and height-data export share this field. Noise is sampled once per terrain vertex during that update, not during each shadow-ray step. The hydraulic simulation keeps its original height field, so this detail does not accumulate or change the erosion result. Both current and initial display heights receive the same displacement; soil and erosion channels remain unchanged.

The mesh remains 512 × 512, with no tessellation. UV scale ranges from 2 to 8; at 8 the finer noise layer has about two terrain vertices per lattice cell. The denser texture samples the smooth noise without increasing mesh resolution. Fine cast shadows remain limited by the existing shadow-ray spacing and bias.

**Fast area shadows** is on by default. It traces eight shadow rays (4 × 2 angular samples, up to 32 height-field steps each) at half the canvas width and height. Depth passes at both resolutions exclude hidden terrain before expensive shading. The eight visibility results and surface normals are stored separately from the lighting; four neighboring shadow pixels are combined using depth and normal agreement at full resolution. The original 16 light samples remain, each sharing a shadow result with one neighboring row.

Where a thin silhouette has no compatible half-resolution sample, the shader computes eight shadow rays locally instead of borrowing shadows across an unrelated surface. This keeps the terrain outline at full resolution. The half-resolution pass has roughly one eighth of the original maximum shadow checks for the same visible area, before depth passes, reconstruction and edge fallbacks; overall FPS gains depend on the view. The eight-sample approximation and lower shadow resolution can still soften small shadow details or show bands.

Turn **Fast area shadows** off to compare with the original 16-sample, full-resolution area shadows without regenerating the terrain. **Light shadows** remains the master switch.

With **Fast area shadows** off, each of the 16 light samples checks up to 32 positions along the finite segment to the window, including the emitter endpoint. This gives approximate soft shadows and prevents submerged light samples from shining through terrain. Both quality modes use height-field ray marching, not a shadow map, and finite sampling can miss thin occluders or show bands. No temporal noise, accumulation or indirect bounces are added.

The foreground/rear transition spans at most 20% of the smaller window dimension and narrows to zero at its edges. It blends the two lighting models in linear RGB before tone mapping so the mountain does not abruptly change brightness at the window plane. Its HDR contribution fades out as light intensity drops from 1 to 0, preserving a black foreground with the light off, and closes with the aperture when viewed from behind. This is an artistic transition, not an indirect-light simulation; the rear HDR rendering is unchanged.

**Volumetric fog** adds a thin animated mist on the +Z side of the window. Its virtual source uses half the highest displayed terrain point's X and the same Z, including erosion and noise height detail, while Y stays at the window center's height. The beam follows the direction from that source through the window center. A cached GPU reduction updates the peak when the displayed terrain changes or the initial/current height selection changes; it needs no CPU readback and is skipped while fog is inactive. A source on or in front of the window produces no forward fog.

Sixteen steps integrate density and transmission through a frustum that starts at the aperture and expands over eight world units along the beam. Cross-sections stay parallel to the window and preserve its shape. **Spread (°)** independently controls expansion relative to distance along the beam (0–45°, default 15°). Zero makes its sides parallel. A quintic density fade softens the side faces, ramps in over the first 0.5 world units, and fades out from distance 3 to 8 along the beam. A seeded 32³ noise texture supplies two scales of variation and drifts slowly in world space. Changing speed is continuous, and speed zero freezes the drift independently of erosion. Higher noise frequency makes the variations smaller.

The fog follows the window's position and shape, with approximate scattering that fades with distance from the aperture and responds to the area-light intensity. Density also falls exponentially with height above the floor at world Y = 0, halving every world unit; this factor stays at one below the floor. This height falloff is independent of window position and does not follow individual mountain slopes. Camera depth stops it at terrain and the black base. It adds no density behind the window and leaves the rear HDR lighting unchanged, although foreground mist can appear in front of that view. The pass runs after terrain and before the height-map overlay; disabling fog, setting its intensity to zero, or turning the area light off skips it. This first version has no additional light-shadow rays or volumetric shafts. It uses sixteen full-resolution steps and conservative MSAA depth, so fine density details and silhouette edges are approximate.

SVG, paper preview, ink layers, mesh contours and the old line-layer demo remain removed. PNG capture and height-data JSON export remain; height data contains the terrain surface, with the base generated only for rendering.

## Post-processing

The pass order follows [Codevember 2026's pipeline](https://spite.github.io/codevember-2026/modules/pipeline/explainer.html): terrain → ambient occlusion → fog → depth of field → dust → bloom → display. The implementation is local Rust/WGSL and retains Beyond's existing tone mapping and exposure. Color filtering uses linear RGBA16F intermediates, with the sRGB display conversion only at the end. The height-map overlay is drawn afterward, and PNG exports include the effects. Height-data exports also include their settings.

- **Ambient occlusion:** half-resolution screen-space horizon sampling (eight directions, four steps each), reconstructed normals from depth, and a depth-aware blur/upscale. It darkens creases in the rendered surface before fog is added. Radius and bias are in world units. This is screen-space AO, so hidden/offscreen terrain cannot contribute; it is not the reference's temporal GTAO/GI implementation.
- **Depth of field:** half-resolution signed circle of confusion, tile-based foreground blur expansion, and an adaptive disc gather of 8–48 samples. Focus distance is measured along the camera's view direction in world units. Perspective uses a thin-lens depth ratio; orthographic mode uses a linear artistic focus ramp. Max blur is a radius in render pixels, capped at 32. Aperture zero or Max blur zero bypasses it. This uses the moving-view gather approach, without the reference's accumulated lens renders. Inside the aperture, sky has far-plane depth and visible terrain supplies its own depth. Outside it, a lens-only black occluder at the window plane replaces hidden rear depths, while nearer foreground terrain keeps its actual depth. This keeps the aperture edge consistent where sky meets mountains, follows window/camera movement in both projections, and leaves AO, fog occlusion and lighting depth unchanged. The fog's lens blur follows the surface/background depth rather than a separate volume depth.
- **Bloom:** up to six downsampled levels with tent filtering, soft threshold, and normalized upsampling. Intensity redistributes the selected highlights into the blur rather than raising the scene's exposure. Radius controls how much the wider levels contribute. Threshold is in the existing tone-mapped linear range (0–1), not raw HDR radiance.

Ambient occlusion, depth of field and bloom start enabled. Dust bokeh starts disabled and shares the window's light volume with the fog. Each effect has its own toggle. The seeded dust motes drift in world space. Beyond draws them once after scene focus, as in [Day 16's dust](https://github.com/spite/codevember-2026/blob/main/16/atmosphere.js). Motes near the focus plane stay small. Defocused motes spread their light across larger discs. Terrain and the base occlude them.

## Controls

Beyond opens with a single tracking selector offering **Off**, **Local camera - Digit** and **Local camera - Kinect**. Press `/` to open the full controls and press it again to return. Both views share the current tracking mode and scene settings. You can select **WebSocket** in the full controls.

- **Window:** width, height and XYZ position in world units; **Light intensity** (0–20), **Light shadows** (master on/off), and **Fast area shadows** (on: eight samples at half resolution; off: original 16 samples at full resolution). All update live without restarting erosion.
- **Kinetic window** offers a **Mode** selector (**Off** by default, **WebSocket**, **Local camera - Digit**, or **Local camera - Kinect**), **X span** (1–24, default 12), **X offset** (−6–6, default 0), **Width scale** (0.1–3, default 1), **Smoothing (s)** (0–1, default 0.18), status and tracked hand count. **Off** gives manual control of the rectangle.
- **Volumetric fog:** **Enabled**, **Intensity** (0–0.1, default 0.023), **Speed** (0–0.1 world units/second along the main drift axis, default 0.019; zero freezes it), **Noise frequency** (0.2–3, default 2.05), and **Spread (°)** (0–45°, default 15°). Changes do not restart erosion.
- **Post-processing → Ambient occlusion:** **Enabled**, **Intensity** (0–2, default 0.6), **Radius** (0.02–2, default 0.35), **Bias** (0–0.1, default 0.015), **Power** (0.5–4, default 1.5).
- **Post-processing → Depth of field:** **Enabled**, **Focus distance** (0.1–80, default 28), **Aperture** (0–0.1, default 0.025), **Max blur (px)** (0–32, default 12). Larger aperture increases blur away from the focus plane.
- **Post-processing → Dust bokeh** has controls for count (default 2,048), intensity (0.24), grain radius in world units (0.018), and drift speed (0.035). Zero speed freezes the motes. Turning off depth of field shows them in focus.
- **Post-processing → Bloom:** **Enabled**, **Intensity** (0–0.3, default 0.08), **Radius** (0–1, default 0.7), **Threshold** (0–1, default 0.65). Lower threshold includes more of the image. All post controls update live without resetting erosion.
- **Mountain range:** original lateral/radial/noise layouts, seed, direction, height, ridge shape, scale and noise. Changes regenerate terrain and reset erosion.
- **Erosion:** pause, stop step, steps per frame, single batch and the original water/sediment controls.
- **Noise height map:** **Enabled**, **Intensity** (0–0.02 world units) and **UV scale** (2–8) adjust actual terrain displacement live without resetting erosion.
- **Material & HDR:** material color, roughness and metallic apply to both sides. HDR brightness/orientation and **HDR shadows** affect the rear terrain and the short transition at the aperture. Environment defaults to 1.05, azimuth −74° and elevation 17°. HDR shadows start disabled.
- **Camera:** orbit (−75° to +75°), elevation (minimum 0°), projection, distance/bounds and reset. Drag to orbit, Shift + drag to pan, scroll to zoom.
- **Height map:** initial/current terrain selection and optional channel overlay.
- **Save PNG / Cmd+S / Ctrl+S:** capture the rendered canvas without the controls.
- **Save height data:** export interleaved displayed height, displayed initial height, deposited soil and erosion channels with settings. The first two channels include the active noise height detail.
- **Status:** simulation steps, FPS and errors. Initialization/rendering errors automatically expand this folder.

The URL carries the seed. `?paused=1` starts before erosion and `?steps=2400` selects the stopping step. With identical settings and hardware the original terrain simulation remains reproducible.

## Kinetic window control

**WebSocket** receives Kinetic Station's `skeleton` messages through the same-origin `/kinetic-ws` proxy. The default upstream is `ws://192.168.1.135:8787`. Set `KINETIC_WS_URL` when starting the dev or preview server to override it. HTTPS preview clients use WSS to the proxy. A separately hosted static build needs the same proxy route for this mode.

Both local modes show a mirrored camera preview in the lower-left corner. The first use downloads the MediaPipe runtime and the selected model. Tracking runs on the viewing device. Switching modes, hiding the tab or leaving the page releases the camera.

**Local camera - Digit** uses Digit's hand tracker. Allow camera access and hold both hands in view, with the tips of your two index fingers and two thumbs framing an opening. Each fingertip moves one corner on the window's XY plane. Raising or tilting one hand tilts that side of the opening. Tracking accounts for the video's aspect ratio and uses the current window Y as its vertical midpoint when you enter Digit mode. **Position Z** moves the plane in depth.

**X span** calibrates how far the fingers move in world units. **Fingertip scale** (0.5–3, default 1.5) scales both axes about the center of the camera image, so a smaller hand gesture can open a larger window. **Width scale** provides an additional horizontal adjustment. Each fingertip has its own smoothed position. With fewer than two hands, the four corners ease back over one second to the rectangle in place when you entered Digit mode. A gap of 500 ms in camera updates also starts the return. A valid two-hand gesture takes over from the visible shape at any point. If both hands are detected but their tips cannot define a convex opening, the window holds its current shape. Height-data exports include the displayed gesture's four world-space XY pairs. Leaving Digit restores the previous rectangle.

**Local camera - Kinect** uses Kinetic's full-body pose model. It shares the rectangular window mapping with **WebSocket**. Kinetic applies mirroring, then Beyond normalizes image landmarks by the source video dimensions. The body center is the average of both shoulders and both hips, falling back to the shoulder midpoint when the hips are unavailable in upper-body framing. Each palm is estimated from the body model's wrist, index and pinky landmarks. All required points must be inside the video and have visibility of at least 0.5 when a score is supplied. With normalized body center `c` and palm positions `l` and `r`, the mapping is

```text
X     = (c − 0.5) × X span + X offset
Width = |r − l| × X span × Width scale
```

The body center remains the window center even when the hands are asymmetric. X is limited to −6…6 and width to 0.25…12. Window Y, Z and height remain adjustable, and the aperture, area light, shadows and fog all follow the resulting rectangle.

The center and both palm positions are animated independently at render-frame rate with exponential smoothing, including initial acquisition and reacquisition. Smoothing is a time constant in seconds. Higher values respond more slowly and zero applies samples directly. Mapping changes are smoothed too. Missing or low-confidence landmarks, invalid frames and gaps over 500 ms hold the last displayed window. WebSocket mode retries a dropped connection. Height-data exports include the input mode, mapping settings and effective window position and width.

Per request, no tests are added or run for this stage. Validation is limited to build/startup errors; visual assessment belongs to the user.
