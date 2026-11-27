# IFU See It

Browse, cache, explore and analyze public astronomy IFU (integral field unit)
datacubes in the browser. The UI is TypeScript + React; the data handling and
analysis are a Rust library compiled to WebAssembly.

See [`docs/plans/phase-1.md`](docs/plans/phase-1.md) for the Phase 1 plan.

## Prerequisites

- Rust (stable) with the WASM target: `rustup target add wasm32-unknown-unknown`
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/)
- Node.js 22+ and [pnpm](https://pnpm.io/)

## Development

```sh
cd web
pnpm install
pnpm dev          # builds the WASM package, then starts Vite on http://localhost:5173
```

## Checks

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd web && pnpm typecheck && pnpm lint && pnpm test && pnpm e2e
```
