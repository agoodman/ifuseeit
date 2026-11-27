# IFU See It — Phase 1 Plan

**Branch:** `phase-1` (off `main`)
**Status:** Implemented on `phase-1`. See §13 for where the implementation departed from this plan.

## 1. Goal

Ship a locally runnable web app, backed by a Rust library compiled to WebAssembly, that lets a user:

1. **Browse** the public IFU datasets available to the app.
2. **Fetch** a dataset into a local, persistent browser cache.
3. **Explore** it with a linked spectrum strip and 2D slice view.
4. **Analyze** it with one analysis: a rotation fit that reports the center of rotation, the 3D normal of the rotation plane relative to the observer, and how fast the contents rotate.

### Non-goals for Phase 1

- More analyses (moment maps, line ratios, stellar kinematics, Voronoi binning, and so on). See §12.
- Data sources other than SDSS MaNGA. The code will be structured so more sources can be added later.
- A public deployment. Phase 1 runs on `localhost` (see §4.4 for why a proxy is needed anyway).
- Mobile layouts. Desktop browsers only (recent Chrome, Firefox and Safari).

## 2. Data source: SDSS MaNGA DR17

MaNGA is the best fit for Phase 1:

- **Size:** about 11k galaxy datacubes, all with the same format and documentation.
- **Openness:** fully public, with no authentication.
- **Manageable files:** each cube is tens to hundreds of MB, which is realistic for a browser.
- **Built-in reference results:** the MaNGA Data Analysis Pipeline (DAP) publishes velocity maps we can check our analysis against.

Facts I checked against the live server on 2026-11-27:

| Item | URL pattern (base `https://data.sdss.org/sas/dr17/manga/spectro/`) | Observed size |
|---|---|---|
| Summary catalog | `redux/v3_1_1/drpall-v3_1_1.fits` | 75 MB |
| Cube, 19-fiber IFU | `redux/v3_1_1/8485/stack/manga-8485-1901-LOGCUBE.fits.gz` | 39 MB (gz) |
| Cube, 127-fiber IFU | `redux/v3_1_1/7443/stack/manga-7443-12703-LOGCUBE.fits.gz` | 212 MB (gz) |
| DAP maps (validation) | `analysis/v3_1_1/3.1.0/HYB10-MILESHC-MASTARSSP/7443/12703/manga-7443-12703-MAPS-HYB10-MILESHC-MASTARSSP.fits.gz` | 11 MB (gz) |
| Thumbnail | `redux/v3_1_1/{plate}/images/{ifudesign}.png` | ~240 KB |

**Important:** the SAS server does **not** send `Access-Control-Allow-Origin`, so the browser cannot `fetch()` cubes from it directly. Thumbnails still work as plain `<img>` tags. See §4.4.

What a LOGCUBE contains:

- **Shape:** `NAXIS1 × NAXIS2 × NAXIS3` = x × y × λ. The spatial size is about 32² to 74² spaxels at 0.5″/spaxel. There are 4563 log-spaced wavelength channels covering about 3622–10354 Å, in **vacuum** wavelengths.
- **HDUs we use:**
  - `FLUX`, `IVAR` and `MASK`: the data cube, its inverse variance and its quality flags.
  - `WAVE`: the wavelength of each channel.
  - `RIMG`: an r-band image for the detail view.
  - The primary header, plus the WCS in the `FLUX` header.
- **HDUs we skip:** all the others.

### A note on "frequency buckets"

Optical IFU cubes are sampled in wavelength, and each sample is a channel. In the UI each channel is one bucket, labeled by wavelength only, for example `λ 6563.2 Å · ch 2741`.

## 3. Architecture

```
┌──────────────────────── Browser (main thread) ────────────────────────┐
│  Web UI (TypeScript + React + Vite)                                    │
│   ├─ NavShell: title bar "IFU See It", back button, hash router        │
│   ├─ BrowseView: catalog table/grid, search, filters                   │
│   └─ DatasetView: metadata, fetch/cache controls, Explorer, Analyses   │
│        └─ Explorer: SliceView (top) / SpectrumStrip (bottom)           │
│                         ▲  typed RPC (Comlink), transferable buffers   │
├─────────────────────────┼──────────────── Web Worker ─────────────────┤
│  DataWorker                                                            │
│   ├─ CacheManager: OPFS blobs + IndexedDB metadata                     │
│   ├─ Downloader: fetch → progress → OPFS (streamed)                    │
│   ├─ DecompressionStream('gzip') → chunks                              │
│   └─ ifu-wasm (Rust → WASM)                                            │
│        └─ ifu-core: FITS, Cube, rendering helpers, analyses            │
└────────────────────────────────────────────────────────────────────────┘
           │ fetch /sas/...  (same-origin)
           ▼
   Vite dev/preview proxy  ──►  https://data.sdss.org/sas/...
```

All the heavy work runs in a Web Worker so the UI never blocks: downloading, decompressing, parsing and analysis. The main thread only receives small results, such as an RGBA slice, a decimated spectrum or a fit result, as transferable buffers.

### 3.1 Repository layout

```
ifu-see-it/
├─ Cargo.toml                 # workspace
├─ crates/
│  ├─ ifu-core/               # pure Rust, no wasm deps; all logic + tests
│  │  └─ src/{fits/, cube.rs, spectrum.rs, render.rs, cosmology.rs,
│  │          kinematics/{velocity_map.rs, disk_fit.rs, result.rs}, source/manga.rs}
│  ├─ ifu-wasm/               # thin wasm-bindgen layer over ifu-core
│  └─ xtask/                  # native CLI: catalog build, validation runs
├─ web/
│  ├─ package.json, vite.config.ts, tsconfig.json
│  ├─ public/catalog/manga-dr17.json   # generated by `cargo xtask catalog`; gitignored
│  └─ src/{app/, views/, components/, worker/, wasm/ (generated), lib/}
├─ tests/fixtures/            # tiny synthetic FITS files
└─ docs/plans/phase-1.md
```

`ifu-core` is pure Rust, so the whole analysis can be tested natively with `cargo test`, without a browser or a WASM toolchain. `ifu-wasm` only converts data at the boundary.

## 4. Rust library (`ifu-core` / `ifu-wasm`)

### 4.1 FITS I/O

- **Approach:** a small FITS reader of our own, rather than `fitsio`, which wraps the C library cfitsio and doesn't build for WASM.
- **Scope:** header parsing (2880-byte blocks, 80-character cards, CONTINUE), plus image HDUs with BITPIX −32, −64, 32 and 16, with BSCALE/BZERO. It also needs a minimal BINTABLE reader, used only by `xtask` for `drpall`.
- **Alternative:** the `fitsrs` crate is pure Rust, WASM-capable and used by Aladin Lite. M1 starts with a half-day spike to decide between it and our own reader. The main criterion is whether we can stream it and skip HDUs we don't need.
- **Streaming:** the worker pushes decompressed chunks into a `FitsStreamReader`. The reader parses each header as it arrives and decides per HDU whether to keep the data or skip it. Peak memory is roughly what we keep, not the whole uncompressed file (about 500 MB for a 127-fiber cube).
- **Byte order:** data is converted from big-endian to native once, at load time.

### 4.2 Cube model

```rust
pub struct Cube {
    nx: usize, ny: usize, nchan: usize,
    flux: Vec<f32>,        // [chan][y][x], so a channel slice is contiguous
    ivar: Vec<f32>,
    good: BitVec,          // MASK & DONOTUSE == 0, packed (25 MB → ~3 MB)
    wave: Vec<f64>,        // Å, vacuum
    wcs: Wcs2D,            // CRPIX/CRVAL/CD for the spatial axes
    meta: CubeMeta,        // plateifu, z, object RA/Dec, etc.
}
```

- **Memory:** a 74×74×4563 cube needs about 100 MB for `flux` plus about 100 MB for `ivar`, which is acceptable.
- **Layout:** the FITS axis order makes each channel slice contiguous in memory, so the slice view and summed spectra are fast. A single spaxel's spectrum is a strided read, which is fine at this size.

### 4.3 Rendering helpers (in Rust, so they're fast and testable)

- `integrated_spectrum(mode)`: the sum or median over good spaxels, for each channel. Computed once per cube and cached.
- `spectrum_envelope(ch_start, ch_end, n_bins)`: the min, max and mean for each pixel-column bin. This lets the strip draw 4563 channels at any width without aliasing.
- `slice(ch, window)`: one channel, or the mean over ±`window` channels to reduce noise.
- `slice_rgba(ch, window, scale, cmap, clip)`: produces RGBA bytes for direct drawing with `putImageData`.
  - Scales: linear, asinh and log.
  - Clipping: by percentile.
  - Colormaps: viridis, inferno, gray and a diverging RdBu (for velocity maps).
  - Masked spaxels come out fully transparent.
- `spaxel_spectrum(x, y)`.

### 4.4 Getting the data into the browser (CORS)

SAS sends no CORS headers, so:

- **Phase 1:** Vite `server.proxy` and `preview.proxy` map `/sas/*` to `https://data.sdss.org/sas/*`. The app always requests same-origin `/sas/...`.
- **Later:** a hosted deployment would need a tiny edge proxy, such as a Cloudflare Worker, or a mirror. The URL builder is the single place to change that.

### 4.5 WASM API surface (draft)

```ts
class CubeLoader { push(chunk: Uint8Array): void; finish(): Cube }
class Cube {
  dims(): { nx, ny, nchan }
  wavelengths(): Float64Array
  meta(): CubeMeta
  spectrumEnvelope(start, end, bins, mode): Float32Array   // [min,max,mean]*bins
  sliceRgba(ch, opts): Uint8ClampedArray
  sliceStats(ch, window): { min, max, p01, p995 }
  spaxelSpectrum(x, y): Float32Array
  velocityMap(opts): VelocityMap        // see §6
  fitRotation(opts): RotationResult     // see §6
}
```

Results are plain structs that cross the boundary through `serde-wasm-bindgen`. Large arrays cross as typed arrays.

## 5. Web UI

**Stack:** TypeScript, React 18, Vite, Zustand for app state, `@tanstack/react-virtual` for the 11k-row catalog, Comlink for worker RPC, and Vitest plus Playwright for tests. Both visualizations are custom Canvas2D components rather than a charting library. The interactions are specific and the data is dense, so a library would fight us more than help.

### 5.1 Navigation shell

- A persistent **title bar** reads **"IFU See It"**.
- **Browse view** (`#/`): the title bar shows just the title.
- **Dataset view** (`#/dataset/{plateifu}`): a **← Back** button appears at the left of the title bar, followed by the title and then the dataset name as a breadcrumb.
- The browser's Back button does the same thing as the in-app Back button, because both are driven by the hash route.
- Deep links work: opening `#/dataset/7443-12703` directly lands on that dataset.
- A small cache indicator on the right of the title bar shows usage and opens a "Manage cache" panel.

### 5.2 Browse view (macro level)

- **Data:** a virtualized table of the catalog. You can switch to a thumbnail grid.
  - Columns: plate-IFU, MaNGA ID, RA/Dec, redshift, IFU size (19/37/61/91/127 fibers), axis ratio b/a, a stellar-mass proxy and whether it's cached.
- **Search and filters:**
  - Search by plate-IFU or MaNGA ID.
  - Filters: redshift range, IFU size, "cached only" and "likely disk (b/a < 0.8)".
- **Sorting:** by any column.
- **Hover:** shows the SDSS thumbnail.
- **Selection:** clicking a row opens the dataset view.

The catalog is a static JSON file, generated offline by `cargo xtask catalog` from `drpall-v3_1_1.fits`. It is filtered to galaxy targets with no critical `DRP3QUAL` flags and trimmed to the fields above. That's about 11k rows, roughly 1.5 MB raw or under 400 KB gzipped.

The generated file is **not** checked into git; each machine builds it once during setup.

- `cargo xtask catalog` downloads `drpall-v3_1_1.fits` (75 MB) into a gitignored `.cache/` directory, and skips the download if it's already there. It then writes the JSON.
- `pnpm dev` checks for the JSON at startup. If it's missing, it fails with a message telling you to run `cargo xtask catalog`.
- The README setup steps include this command.
- The Playwright tests use a small fixture catalog, so they don't need the real one.

### 5.3 Dataset detail view

From top to bottom:

1. **Header card:** thumbnail, identifiers, coordinates, redshift, IFU size, catalog photometry (b/a, PA, R_e) and links to the SDSS pages.
2. **Data card:**
   - Not cached: the expected download size and a **Fetch** button.
   - While downloading: a progress bar (bytes, rate, estimated time) and Cancel.
   - Cached: the cached size, fetch date and **Remove from cache**.
   - After fetching, a "Loading cube…" step covers decompression and parsing, with its own progress.
3. **Explorer** (§5.4): shown once the cube is loaded.
4. **Analyses panel** (§6): a **Run rotation fit** button, options and results. Results can be overlaid on the Explorer.

### 5.4 Explorer: vertical stack

```
┌──────────────────────────────────────────────┐
│  SliceView  (2D pixel data for selected ch)  │  layer: [Flux ▾] scale [asinh ▾] cmap [inferno ▾]
│   ▪ nearest-neighbor upscaled, square pixels │  window: ±0 ch   clip: 1–99.5%
│   ▪ colorbar, hover readout (x,y,Δα,Δδ,val)  │  overlays: ☐ center ☐ major axis ☐ contours
├──────────────────────────────────────────────┤
│  SpectrumStrip (all channels, horizontal)    │
│   ▪ integrated spectrum envelope             │
│   ▪ hover: vertical cursor + label           │
│   ▪ selected: solid marker line              │
│   ▪ ticks for Hα, Hβ, [OIII], [NII], [SII]…  │
│     at the galaxy's redshift                 │
└──────────────────────────────────────────────┘
```

**SpectrumStrip** behavior:

- **Layout:** the x-axis runs from channel 0 to `nchan−1`. It is shown on a wavelength scale, which is close to linear in log-λ. The y-axis is the integrated flux and can switch between linear and asinh.
- **Hover:** the cursor snaps to the channel under the pointer. A thin vertical line follows it, with a label beside it: `λ 6563.2 Å · ch 2741`. The label moves to the other side of the line near the right edge so it never gets clipped.
- **Click:** selects that channel. The selection draws as a solid accent line, and SliceView re-renders that channel.
- **Keyboard:** `←` and `→` step one channel, `Shift+←` and `Shift+→` step ten, and `Home` and `End` jump to either end. The strip is focusable.
- **Zoom:** the wheel or a drag-brush zooms, and double-click resets. At full width there are about 4.5 channels per screen pixel, so zoom is what makes single channels easy to pick. The minimap and handles stay simple in Phase 1.
- **Emission-line ticks:** a click on a tick jumps to that channel. This is the quickest way to see the gas, for example by clicking Hα.

**SliceView** behavior:

- **Defaults:** when the cube loads, the selected channel is the one nearest redshifted Hα if it's within range, and the middle channel otherwise.
- **Hover:** shows the spaxel's coordinates and value.
- **Layers:** Flux (default), and after a rotation fit: Velocity, Model and Residual.

**Performance target:** a new channel appears in under 16 ms after a click on a 74×74 cube. The slice is 5.5k pixels, so this is easy.

## 6. Analysis: rotation fit

### 6.1 Method

**Step 1: velocity map.** For each good spaxel:

- Take a window of ±40 Å around redshifted Hα (vacuum 6564.61 Å, using the catalog redshift `z`).
- Fit a linear continuum from sidebands, then a Gaussian to Hα. [NII] λλ6549.86, 6585.27 are fitted too, with the same velocity, because they blend with Hα in the wings.
- Keep the spaxel if its S/N ≥ 3, which is configurable.
- The line-of-sight velocity is `v = c · (λ_obs / (λ_rest·(1+z)) − 1)`, relative to the systemic redshift.
- **Output:** `v[y][x]`, `σ_v[y][x]` and a validity mask.

**Step 2: tilted-disk model.** We fit a thin rotating disk to the velocity map with weighted Levenberg–Marquardt, using the `levenberg-marquardt` crate on `nalgebra`; both work in WASM. The model is:

```
v_model(x,y) = V_sys + V_rot(R) · sin(i) · cos(θ)
V_rot(R)     = V_max · (2/π) · arctan(R / R_t)

where, relative to the center (x0, y0):
  sky offset along major axis   x' =  (Δx)·sin(PA) + (Δy)·cos(PA)   (E–N sky axes)
  sky offset along minor axis   y' = −(Δx)·cos(PA) + (Δy)·sin(PA)
  in-disk radius                R  = sqrt(x'² + (y'/cos i)²)
  in-disk azimuth               cos θ = x' / R
```

- **Free parameters:** `x0, y0, PA, i, V_sys, V_max, R_t`.
- **Initial guesses:**
  - The center comes from the flux-weighted centroid of the r-band image.
  - PA comes from the axis that maximizes the velocity gradient.
  - The inclination comes from the catalog axis ratio, using `cos²i = (q² − q0²)/(1 − q0²)` with `q0 = 0.2`.
- **Inclination prior:** inclination and `V_max` are strongly degenerate in kinematics-only fits, especially below about 30°. So the photometric inclination enters as a Gaussian prior by default. The UI can switch it to "free" or "fixed".
- **Outliers:** the fit runs once, clips residuals beyond 3σ and fits again.
- **Uncertainties:** come from the covariance matrix and are scaled by √χ²_red.

### 6.2 Outputs

| Quantity | Definition / units |
|---|---|
| **Center of rotation** | `(x0, y0)` in spaxels, plus RA/Dec and offset (″) from the IFU center |
| **Kinematic PA** | Degrees east of north, pointing to the **receding** side of the major axis |
| **Inclination** | Degrees, with its source (prior, free or fixed) |
| **Rotation-plane normal** | Unit vector in the observer frame `(ê_East, ê_North, ê_toward-observer)`: `n̂ = (±sin i·cos PA, ∓sin i·sin PA, cos i)` |
| **Spin axis** | `L̂ = s·sin i·k̂ ± cos i·ẑ`, where `k̂` is the minor-axis direction and `s` is fixed by which side is receding. Its sky-projected part is fully determined. The sign of its line-of-sight component is **ambiguous**, because a velocity map can't tell which side of the disk is nearer. We report both solutions and say so in the UI. |
| **Systemic velocity** | `V_sys` in km/s, relative to the catalog z |
| **Rotation speed** | `V_max` (deprojected, km/s), plus the turnover radius `R_t` in ″ and kpc |
| **Angular speed** | Inner solid-body `ω₀ = 2V_max/(π·R_t)` and `ω(R_e)` in km/s/kpc and rad/s, plus the rotation period at R_e in Myr |
| **Fit quality** | χ²_red, residual RMS (km/s), number of spaxels used, and a `status` (ok, low-S/N, too-face-on or did-not-converge) with a plain-language message |

To turn arcseconds into kpc we use the angular-diameter distance for a flat ΛCDM cosmology (Planck18: H0 = 67.66, Ωm = 0.3097). This is a small numerical integral in `cosmology.rs`, tested against reference values.

### 6.3 Visualization of results

- A results card with the table above.
- A small 3D orientation glyph: an SVG disk ellipse with the normal or spin arrow, plus a toggle between the two ambiguous solutions.
- SliceView overlays: a center marker, the receding and approaching major axis, and an ellipse at R_e.
- SliceView layers: Velocity (diverging colormap centered on 0), Model and Residual.
- Results are cached per dataset, parameters and library version, so reopening a dataset shows them instantly.

### 6.4 Known limitations (surfaced in the UI)

- Gas-poor galaxies, such as ellipticals, have no usable Hα, so the fit reports `status: low-S/N`. Stellar kinematics, which would cover them, is a later phase.
- Galaxies close to face-on (i < 20°) give poorly constrained PA and V_max.
- MaNGA spaxels (0.5″) are smaller than the PSF (about 2.5″ FWHM), so neighboring spaxels are correlated and the formal uncertainties are optimistic. We'll note this, and binning is deferred.
- Disturbed or merging systems break the thin-disk model. Large residuals flag them.

## 7. Local cache

- **Storage:**
  - Blobs go in the Origin Private File System (OPFS), written in the worker with `createSyncAccessHandle`.
  - Metadata goes in IndexedDB: id, source URL, bytes, ETag/Last-Modified, fetched-at and last-opened.
- **What's stored:** the original `.fits.gz`, which is the source of truth and the smallest form (39–212 MB).
  - Opening a cached dataset means decompress plus parse, an estimated 2–4 s for 127-fiber cubes. M3 measures this.
  - If it's over about 5 s, we add a derived cache of the kept HDUs as raw little-endian arrays, which skips the decompress and parse.
- **Persistence:** we request `navigator.storage.persist()` and show `navigator.storage.estimate()` in the Manage-cache panel. That panel lists entries with sizes, a delete action and "Clear all".
- **Downloads:** streamed straight to OPFS with progress and can be cancelled. An interrupted download restarts from the beginning.
- **Analysis results:** stored as small JSON records in IndexedDB.

## 8. Testing & validation

| Layer | What |
|---|---|
| `ifu-core` unit tests | Header and card parsing edge cases, BITPIX/BSCALE handling, streaming with arbitrary chunk boundaries, slice and envelope math, colormap and percentile correctness, and cosmology against reference distances. |
| Synthetic cubes | A generator in `ifu-core` (test-only) builds cubes containing a rotating disk with known `x0, y0, PA, i, V_max, R_t` and Hα plus noise. Tests assert we recover the parameters within tolerance across a grid of inclinations and S/N. This is the main correctness check for the analysis. |
| Real-data validation | `cargo xtask validate` runs natively on 8–10 hand-picked MaNGA disks covering a range of inclinations and IFU sizes. It compares our Hα velocity maps with the DAP `EMLINE_GVEL` Hα maps (target: median absolute difference ≤ 15 km/s), and our kinematic PA with the PA from fitting the same model to the DAP map (target: ≤ 10°). The results go into a markdown report. |
| `ifu-wasm` | A `wasm-bindgen-test` smoke test in headless browsers that loads a fixture cube and calls each method. |
| Web | Vitest for routing, store and formatting logic, including the wavelength label. Playwright end-to-end tests cover browse → open dataset → fetch (served from a local fixture, not the network) → hover and click on the strip → slice updates → run the fit → results render. |
| Lint and format | `cargo fmt`, `clippy -D warnings`, `eslint` and `tsc --noEmit`. These become a GitHub Actions workflow once the repo has a remote. |

## 9. Milestones

Each milestone is one or more reviewable commits on `phase-1`, or a PR into it if you prefer. Each has a demoable exit criterion.

| # | Milestone | Exit criterion |
|---|---|---|
| **M0** | Toolchain and skeleton: Cargo workspace, Vite and React app, WASM build (`wasm-pack` or `wasm-bindgen-cli`), worker with Comlink, lint and test scripts, top-level `README` dev instructions | `pnpm dev` shows the title bar, and the worker calls a WASM `version()` |
| **M1** | FITS and Cube core: decide `fitsrs` vs. our own reader, streaming reader, Cube model, rendering helpers, synthetic fixtures | `cargo test` is green; a native `xtask` dumps the dims, wavelength range and a slice PNG from a real cube |
| **M2** | Catalog and browse: `xtask catalog` downloads `drpall` (cached in `.cache/`) and builds the gitignored JSON, BrowseView with search, filters and sort, hash router, Back button behavior | You can browse, filter and open about 11k datasets; deep links work |
| **M3** | Fetch and cache: dev proxy, Downloader, OPFS and IndexedDB cache, Manage-cache panel, DatasetView header and data cards, load timing measured | You can fetch a 127-fiber cube with progress, reload the page and reopen it from cache |
| **M4** | Explorer: SpectrumStrip (envelope, hover cursor and label, click to select, keyboard, zoom, line ticks) and SliceView (colormap, scale, clip, hover readout) | Hovering and clicking the strip updates the slice; meets the < 16 ms target |
| **M5** | Rotation analysis: velocity map, tilted-disk fit, cosmology, results card, orientation glyph, overlays and layers | A synthetic-cube grid passes; it runs end to end in the UI on a real cube |
| **M6** | Validation and polish: `xtask validate` report, error and empty states, loading skeletons, accessibility pass (focus, ARIA on the strip), docs | The validation report meets the targets in §8; the Playwright suite is green |

**Prerequisites on this machine:** Rust 1.99 is installed. **Node is not.** M0 will need Node 22 LTS and pnpm, plus `rustup target add wasm32-unknown-unknown` and `wasm-pack` (or `wasm-bindgen-cli`).

## 10. Risks

| Risk | Mitigation |
|---|---|
| SAS has no CORS, so direct browser fetch is blocked (confirmed) | Dev and preview proxy for Phase 1; hosted proxy deferred |
| Memory: a 127-fiber cube is about 500 MB uncompressed | Stream-parse and keep only FLUX, IVAR, mask bits and WAVE (about 200 MB); everything runs in a worker; test in Safari, which is the strictest |
| Kinematics-only inclination is poorly constrained | Photometric prior by default; clear status messages; report the near-side ambiguity honestly instead of hiding it |
| Many galaxies have no usable Hα | Detect it and report `low-S/N` with a clear message |
| Gzip decompression speed in the browser | Native `DecompressionStream`; fall back to `flate2` in WASM only if needed |
| OPFS quirks across browsers | Feature-detect and fall back to IndexedDB blobs |

## 11. Decisions

| # | Topic | Decision |
|---|---|---|
| 1 | UI stack | TypeScript + React + Vite |
| 2 | Data source | MaNGA DR17 only |
| 3 | Spectral axis label | Wavelength only (Å) |
| 4 | Rotation tracer | Hα only |
| 5 | Catalog JSON in git | Not checked in. It's gitignored and generated on each machine with `cargo xtask catalog` (see §5.2). |
| 6 | Deployment | Local development only |
| 7 | Stretch items | None. Pinned-spaxel spectrum, position–velocity cut and resumable downloads move to §12. |

## 12. Deferred to later phases

- **More analyses:** moment-0/1/2 maps for any line, line-ratio (BPT) maps, stellar kinematics by full-spectrum fitting or cross-correlation, Voronoi binning, kinemetry with harmonic expansion, and a full tilted-ring fit with warps.
- **More sources:** CALIFA DR3, SAMI DR3 and selected MUSE cubes. MUSE cubes are GB-scale, so they would need server-side cutouts.
- **Visualization:** RGB composites from three channel ranges, a 3D volume view of the cube, side-by-side comparison of datasets, and wavelength-range selection, as opposed to single channels, in the strip.
- **Explorer extras:** pinned-spaxel spectrum overlay in the strip, a position–velocity cut along the major axis, and frequency units on the spectral axis.
- **Other tracers:** [OIII] 5008 and Hβ as alternatives to Hα.
- **Infrastructure:** resumable downloads, hosted deployment with an edge proxy, sharing results by URL, and exporting maps and results as FITS or CSV.

## 13. Implementation notes

These are the places where the build departed from the plan above, and the reasons.

- **FITS reader:** I wrote our own rather than spiking `fitsrs`. The streaming, keep-or-skip-per-HDU design needed about 300 lines plus a small BINTABLE reader for `drpall`.
- **Fitting:**
  - The Levenberg–Marquardt solver is a small one of our own, rather than the `levenberg-marquardt` crate, so there's no `nalgebra` dependency.
  - The quality mask is one byte per pixel rather than a packed bit vector. That's 25 MB for a 127-fiber cube, which is acceptable.
- **Toolchain:**
  - React 19, the current release, instead of 18.
  - TypeScript is pinned to 6.x, because typescript-eslint doesn't support TypeScript 7 yet.
  - Node 26, because Homebrew's pnpm depends on it.
- **No derived cache needed.** Loading a cached 212 MB 127-fiber cube (7443-12703) takes 0.9 s in Chromium, far below the 5 s threshold in §7. Only the original `.fits.gz` is stored.
- **Catalog:** 10,214 galaxies. Cubes are excluded for critical DRP3QUAL flags (86), non-galaxy targets (37) and missing redshift (936).
- **Rotation-fit robustness:** real-data validation (`docs/validation/phase-1.md`) led to these additions to §6.1:
  - Several starting position angles and turnover radii.
  - A weak Gaussian prior (σ = 3″) tying the rotation center to the photometric center.
  - The turnover radius is bounded at twice the data's extent.
  - A step-size convergence test.
  - Plain-language notes when the rotation curve is still rising, so V_max is an extrapolation, or when a disk fits poorly (χ²_red > 5 and residual RMS > 20 km/s).
- **Tests:**
  - The WASM smoke test runs under Node (`wasm-pack test --node crates/ifu-wasm`) rather than in headless browsers. The Playwright suite covers the browser.
  - An opt-in Playwright test (`REAL_ARCHIVE=1`) exercises the real archive through the proxy.
- **CI:** no GitHub Actions workflow yet, because the repository has no remote.
