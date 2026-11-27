# IFU See It

IFU See It lets you browse, cache, explore and analyze public astronomy IFU (integral field unit)
datacubes in the browser. Phase 1 covers SDSS MaNGA DR17. The UI is TypeScript and React. The
data handling and analysis are a Rust library compiled to WebAssembly.

- **Browse:** about 10k MaNGA galaxies, with search, filters and sorting.
- **Fetch:** download a datacube into a persistent local cache in the browser.
- **Explore:**
  - The 2D image of a selected spectral channel sits above a strip showing all channels.
  - Hover the strip for a wavelength cursor, then click or use the arrow keys to select a channel.
  - Zoom with the scroll wheel or by dragging.
- **Analyze:** an Hα rotation fit. It reports:
  - the center of rotation
  - the 3D normal and spin axis of the rotation plane, relative to the observer
  - the rotation speed, angular speed and period at the half-light radius

See [`docs/plans/phase-1.md`](docs/plans/phase-1.md) for the plan, and
[`docs/validation/phase-1.md`](docs/validation/phase-1.md) for how the analysis compares with the
MaNGA Data Analysis Pipeline.

## Prerequisites

- Rust (stable) with the WASM target: `rustup target add wasm32-unknown-unknown`
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/)
- Node.js 22+ and [pnpm](https://pnpm.io/)
- `curl`, which `xtask` uses for downloads

## Setup

Build the dataset catalog once per machine. This downloads the 75 MB SDSS `drpall` file into
`.cache/` and writes `web/public/catalog/manga-dr17.json`. Both are gitignored.

```sh
cargo xtask catalog
```

## Development

```sh
cd web
pnpm install
pnpm dev          # builds the WASM package, then serves http://localhost:5173
```

The SDSS archive doesn't allow cross-origin requests, so the Vite dev and preview servers proxy
`/sas/*` to `https://data.sdss.org`. Phase 1 runs locally only.

## Checks

```sh
# Rust
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
wasm-pack test --node crates/ifu-wasm

# Web
cd web
pnpm typecheck && pnpm lint && pnpm test
pnpm e2e          # Playwright against a synthetic cube; no network needed

# Optional: against the real archive (downloads the cubes)
REAL_ARCHIVE=1 REAL_IDS=8485-1901 pnpm exec playwright test real-archive
```

## Developer tasks

```sh
cargo xtask inspect 8485-1901 --png out.png --velocity 0.0407   # fetch, describe, render
cargo xtask synth --out cube.fits.gz                            # synthetic rotating disk
cargo xtask validate                                            # compare with the MaNGA DAP
```

## Layout

| Path | What |
|---|---|
| `crates/ifu-core` | Pure Rust: FITS I/O, cube model, rendering helpers, Hα velocity map, disk fit, cosmology, synthetic cubes |
| `crates/ifu-wasm` | wasm-bindgen bindings over `ifu-core` |
| `crates/xtask` | Developer CLI: catalog, fetch, inspect, synth, validate |
| `web/` | Vite + React app; `src/worker` holds the data worker (cache, downloads, parsing, analysis) |
