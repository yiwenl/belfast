# Beyond stage one implementation plan

> **For agentic workers:** Use superpowers:executing-plans to implement this plan in the current experiment directory. The user's experiment-specific instructions override test and approval steps.

**Goal:** Preserve the mountain simulation, remove SVG, and render black foreground mountains with illuminated rear mountains visible only through a world-space rectangular window.

**Architecture:** One terrain height field and one depth-tested terrain draw. An XY window at a configurable Z draws its white background without depth writes; terrain fragments behind it receive HDR lighting only when their camera ray crosses the aperture. Foreground terrain stays black and writes depth.

**Tech Stack:** Existing Rust/wgpu/WGSL, wasm-bindgen, TypeScript, Vite and Tweakpane.

**Spec:** The design and first-stage scope approved in this chat on 2026-11-15.

## Global constraints

- Work in the user's copied `experiments/beyond` directory; keep mountain generation and erosion unchanged.
- No area light in this stage.
- Do not write or run tests. The user handles visual validation; verify build and browser startup errors only.
- Preserve PNG capture, terrain data export, camera controls and height-map diagnostics.

## Review focus

- The aperture and foreground use the same world-space window plane.
- Orthographic and perspective camera rays both clip rear terrain correctly.
- A window background must not occlude rear terrain.
- Front terrain and rear terrain outside the aperture remain pure black.
- Parameter validation, HDR loading and WebGPU errors remain visible to the user.

## Tasks

- [x] Register and rename Beyond; use development port 5188, preview port 4188 and LAN port 5189.
- [x] Remove SVG, paper preview and unused ink rendering from `web/main.ts`, `web/export.ts`, `src/browser.rs`, `src/scene.rs` and WGSL.
- [x] Add validated `setWindow(x, y, z, width, height)` and window uniforms; keep the terrain generator and erosion shader unchanged.
- [x] Draw the aperture background, apply rear visibility and preserve foreground depth; retain HDR lighting for the rear terrain.
- [x] Expose window, mountain, erosion, rear lighting and camera controls; update README.
- [x] Build the experiment and check runtime startup for errors without tests or visual assessment.

## Verification

- `pnpm --dir experiments/beyond build`: passed (Wasm release, TypeScript, Vite).
- `pnpm --dir experiments/beyond dev`: running at http://localhost:5188/ outside the sandbox; sandbox filesystem watching reported EMFILE, so no watcher code change was needed.
- Chrome startup: WebGPU scene reached 2,400 erosion steps; the Status error field was empty and browser console contained no errors or warnings.
- `web/terrain.ts` and `src/erosion.wgsl` are byte-identical to Mountain Fold.
- Independent read-only code review: no significant findings.
- No tests were added or run, and no visual assessment was performed, as requested.
