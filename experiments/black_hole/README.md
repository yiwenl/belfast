# Black Hole (Luminet 1979)

A Rust/WebGPU particle visualization of a Schwarzschild black hole with a thin Keplerian accretion disk, computed from Jean-Pierre Luminet's 1979 equations (_Astronomy & Astrophysics_ 75, 228–235).

## Equations implemented (`src/luminet.rs`, `src/black_hole.wgsl`)

- **Gravitational lensing (Luminet 1979, Eq. 13):**
  `1/r = -(Q - P + 2M)/(4MP) + (Q - P + 6M)/(4MP) * sn²(γ/2 * √(Q/P) + F(ζ_∞, k))`
  (correcting the well-known `√(P/Q)` misprint in Eq. 13 to match the Schwarzschild ODE and Eq. 11), inverted in `f64` (joined smoothly with the `b ≤ 3√3 M` front-disk branch) into a `96 × 385` GPU lookup table covering both primary (`γ ∈ [0, π]`) and secondary (`γ ∈ [π, 2π]`) images.
- **Keplerian rotation:** `Ω(r) = √(M / r³)` on `r ∈ [6M, 64M]` across 90,000 stippled dots.
- **Intrinsic flux (Page & Thorne 1974 / Luminet Eq. 15)** and **relativistic Doppler + gravitational redshift (Luminet Eq. 19):** `F_obs = F_s(r) / (1 + z)⁴`.
- **Secondary-image occlusion:** rays whose first equatorial crossing falls in `[6M, 64M]` are occluded by the opaque primary disk.

## Run

```sh
pnpm install
pnpm --dir experiments/black_hole dev
```

Open <http://localhost:5192>.

- Left drag: orbit inclination and azimuth
- Scroll: zoom
- `Space`: pause / resume disk rotation
- `R`: reset view
- `H`: hide / show UI
- Tweakpane: switch between **A5 Portrait (148 × 210 mm)** and **Full browser**, adjust **Position Y**, **Dot radius (mm)**, and **Min spacing (mm)** (overlapping-circle dedup), and **Export A5 SVG** (white background, black stroke, 10 mm margin, nearest-neighbor sorted for minimal plotter travel, 1 `<circle>` per visible particle in `#primary` / `#secondary` groups)

## Checks

```sh
cargo test -p belfast-experiment-black-hole
cargo clippy -p belfast-experiment-black-hole --all-targets -- -D warnings
cargo check -p belfast-experiment-black-hole --target wasm32-unknown-unknown
pnpm --dir experiments/black_hole test
pnpm --dir experiments/black_hole build
```
