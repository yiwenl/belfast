# Belfast

Rust/`wgpu` rendering library with a WebAssembly package for the browser.

The TypeScript WebGPU library is frozen under [`archive/`](archive/).

## Quick start

Native:

```bash
cargo run -p belfast --example triangle
```

Same Rust example in the browser:

```bash
./scripts/wasm-example.sh triangle
```

TypeScript gallery (`@belfast/wasm`):

```bash
pnpm install
pnpm dev
```

Install the published WebAssembly package in another project with:

```bash
npm install @belfast/wasm
```

```ts
import init, { Device, Draw } from "@belfast/wasm";

await init();
const device = await Device.create(canvas);
```

## Repo layout

Visual snapshots of all 11 workspace experiments: [2026-12-05 gallery](experiments/snapshots/2026-12-05/README.md).

Rust-owned experiment starter (Vite/TypeScript host, axes, mouse orbit, reserved Kinetic input):
[`experiments/template`](experiments/template/README.md). Run `pnpm --dir experiments/template dev` and open <http://localhost:5174>.

The independent particle experiment starts in [`experiments/particles`](experiments/particles/README.md): `pnpm --dir experiments/particles dev`, <http://localhost:5176>.

The minimal courtyard experiment lives in [`experiments/courtyard02`](experiments/courtyard02/README.md): `pnpm --dir experiments/courtyard02 dev`, <http://localhost:5184>.

Reusable GPU vortex rings are available through [`belfast::filament`](crates/belfast/src/filament/README.md), with settings, a stable field buffer and WGSL velocity sampling, alongside `belfast::fluid`.

[`belfast::fluid3D`](crates/belfast/src/fluid3d/README.md) provides a volumetric stable-fluid solver with spherical force injection, vorticity confinement, and pressure projection. Its settings, stable field buffer, and stepping follow the 2D `belfast::fluid` API; `add_force(position, radius, strength)` queues a 3D velocity impulse. Ribbon 03 uses a 64³ volume for mouse interaction.

```
crates/belfast          Native wgpu engine
crates/belfast-wasm     wasm-bindgen facade
packages/belfast-wasm   npm package (@belfast/wasm)
web/                    Vite gallery
docs/                   Rust PRD and API parity
archive/                Frozen TypeScript WebGPU library
```

## Commands

```bash
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p belfast-wasm --target wasm32-unknown-unknown
cargo check -p belfast --examples --target wasm32-unknown-unknown

pnpm build:wasm    # wasm-pack → packages/belfast-wasm/dist
pnpm pack:check    # npm pack --dry-run for @belfast/wasm
pnpm format
pnpm format:check
```

Rust examples: [`crates/belfast/examples/README.md`](crates/belfast/examples/README.md).

The TypeScript gallery (`pnpm dev`) is at `/`. Basic examples use `/basic/?example=colored-triangle`; standalone pages live at `/template/`, `/instancing/`, and `/particles/`.

## WebGPU browser support

Requires Chrome 113+, Edge 113+, or Safari 18+.

## Docs

- [Rust engine docs](docs/README.md)
- [Archived TypeScript API](archive/docs/README.md)
