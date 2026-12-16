# Ribbon 04

Ribbon 04 brings the patterned materials from Mashiro-Collab's `prototypes/circles08` to the [Ribbon 03 particle trails](../ribbon03/README.md). It retains the filament and mouse-fluid simulation, camera, palette controls, optional billboards, lighting, post-processing, canvas presets, and JPG export. See the Ribbon 03 README for the shared controls and keyboard shortcuts.

## Run

With Rust, the `wasm32-unknown-unknown` target, `wasm-pack`, Node, and pnpm installed, run:

```sh
pnpm install
pnpm --dir experiments/ribbon04 dev
```

Open [localhost:5190](http://localhost:5190) in a WebGPU-capable browser. Build with `pnpm --dir experiments/ribbon04 build` and run `pnpm --dir experiments/ribbon04 preview` for [localhost:4190](http://localhost:4190). The `preview:lan` script builds and serves an HTTPS preview on port 5191. Set `LAN_HOST` to the address to bind to.

## Trail materials

- **Pattern ratio (%)** controls the share of whole trails that use a pattern. The default is 50%. At 0% every trail is solid, and at 100% every trail uses a pattern. Each trail keeps its material assignment as it moves. Changing the ratio switches only trails that cross the new threshold.
- **Pattern scale ×** sets the length of the pattern along each trail, from 0.25–4× (default 1). Higher values stretch the motifs along the trail; lower values repeat them more densely. Patterns wrap around the triangular tube and follow its surface as it bends and stretches. Camera movement, canvas resolution and visible trail length do not reposition the pattern.
- Patterns always use black ink on white, independently of the palette. **Color preset** and **Reshuffle** recolor the solid trails and background. The ratio and each trail's choice of solid or pattern stay fixed. **Palette weights** continue to set the relative shares of solid colors.

The wave, dot wave, hex, hex grid, flower, diamond, and maze generators in `web/patterns` come from `Mashiro-Collab/prototypes/circles08/src/patterns`. The atlas retains that prototype's seeded rotation and edge padding, with fixed black-and-white colors.

Surface UVs use the tube's circumference and each history node's creation sample. A tile spans 32 samples at 1×, so patterns stretch with the geometry instead of sliding to maintain a fixed world-space size. The append counter continues across the 800-slot history ring; only its mirrored-repeat phase is sent to the shader to keep long-running animations precise.
