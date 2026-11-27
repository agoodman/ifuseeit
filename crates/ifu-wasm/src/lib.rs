//! wasm-bindgen bindings over `ifu-core`. Keep this layer thin: data
//! conversion at the boundary only; all logic lives in `ifu-core`.

use ifu_core::cube::Cube as CoreCube;
use ifu_core::fits::{Header, Keep, StreamReader};
use ifu_core::kinematics::{RotationOpts, fit_rotation, inclination_from_axis_ratio};
use ifu_core::render::{self, Colormap, RenderOpts};
use serde::Serialize;
use wasm_bindgen::Clamped;
use wasm_bindgen::prelude::*;

fn js_err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(js_err)
}

/// Library version, used to key cached analysis results.
#[wasm_bindgen]
pub fn version() -> String {
    ifu_core::version().to_string()
}

/// Streaming LOGCUBE loader: push decompressed bytes in any chunk size,
/// then call `finish()`.
#[wasm_bindgen]
pub struct CubeLoader {
    reader: StreamReader<fn(usize, &Header) -> Keep>,
}

#[wasm_bindgen]
impl CubeLoader {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> CubeLoader {
        CubeLoader {
            reader: CoreCube::logcube_reader(),
        }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<(), JsError> {
        self.reader.push(chunk).map_err(js_err)
    }

    /// Bytes pushed so far.
    pub fn consumed(&self) -> f64 {
        self.reader.consumed() as f64
    }

    pub fn finish(self) -> Result<Cube, JsError> {
        let hdus = self.reader.finish().map_err(js_err)?;
        let cube = CoreCube::from_logcube_hdus(hdus).map_err(js_err)?;
        Ok(Cube { cube })
    }
}

#[wasm_bindgen]
pub struct Cube {
    cube: CoreCube,
}

#[wasm_bindgen]
impl Cube {
    /// A synthetic rotating-disk cube, for demos and tests.
    pub fn synthetic(size: usize) -> Cube {
        let disk = ifu_core::synthetic::SyntheticDisk {
            nx: size,
            ny: size,
            ..Default::default()
        };
        Cube { cube: disk.build() }
    }

    #[wasm_bindgen(getter)]
    pub fn nx(&self) -> usize {
        self.cube.nx
    }

    #[wasm_bindgen(getter)]
    pub fn ny(&self) -> usize {
        self.cube.ny
    }

    #[wasm_bindgen(getter)]
    pub fn nchan(&self) -> usize {
        self.cube.nchan
    }

    pub fn wavelengths(&self) -> Vec<f64> {
        self.cube.wavelengths().to_vec()
    }

    #[wasm_bindgen(js_name = integratedSpectrum)]
    pub fn integrated_spectrum(&self) -> Vec<f32> {
        self.cube.integrated_spectrum().to_vec()
    }

    #[wasm_bindgen(js_name = spaxelSpectrum)]
    pub fn spaxel_spectrum(&self, x: usize, y: usize) -> Vec<f32> {
        self.cube.spaxel_spectrum(x, y)
    }

    /// Channel image (mean over `ch ± window`), `[y][x]`, NaN where empty.
    pub fn slice(&self, ch: usize, window: usize) -> Vec<f32> {
        self.cube.slice(ch, window)
    }

    /// Broadband image of the field, `[y][x]`.
    pub fn image(&self) -> Vec<f32> {
        self.cube.image().to_vec()
    }

    pub fn meta(&self) -> Result<JsValue, JsError> {
        to_js(&self.cube.meta)
    }

    pub fn wcs(&self) -> Result<JsValue, JsError> {
        to_js(&self.cube.wcs)
    }

    /// (East, North) offset in arcsec of a 0-based pixel from the reference
    /// pixel.
    #[wasm_bindgen(js_name = offsetArcsec)]
    pub fn offset_arcsec(&self, x: f64, y: f64) -> Vec<f64> {
        self.cube.wcs.offset_arcsec(x, y).to_vec()
    }

    /// Run the Hα rotation analysis. `opts` follows `RotationOpts`.
    #[wasm_bindgen(js_name = fitRotation)]
    pub fn fit_rotation(&self, opts: JsValue) -> Result<JsValue, JsError> {
        let opts: RotationOpts = serde_wasm_bindgen::from_value(opts).map_err(js_err)?;
        let result = fit_rotation(&self.cube, &opts).map_err(js_err)?;
        to_js(&result)
    }
}

#[wasm_bindgen]
pub struct RenderedImage {
    rgba: Vec<u8>,
    lo: f64,
    hi: f64,
}

#[wasm_bindgen]
impl RenderedImage {
    /// RGBA bytes, top row first, for `new ImageData(rgba, nx, ny)`.
    #[wasm_bindgen(getter)]
    pub fn rgba(&self) -> Clamped<Vec<u8>> {
        Clamped(self.rgba.clone())
    }

    /// Value mapped to the bottom of the colormap.
    #[wasm_bindgen(getter)]
    pub fn lo(&self) -> f64 {
        self.lo
    }

    /// Value mapped to the top of the colormap.
    #[wasm_bindgen(getter)]
    pub fn hi(&self) -> f64 {
        self.hi
    }
}

/// Render a `[y][x]` image to RGBA. `opts` follows `RenderOpts`.
#[wasm_bindgen(js_name = renderRgba)]
pub fn render_rgba(
    values: &[f32],
    nx: usize,
    ny: usize,
    opts: JsValue,
) -> Result<RenderedImage, JsError> {
    if values.len() != nx * ny {
        return Err(JsError::new("image size does not match nx × ny"));
    }
    let opts: RenderOpts = serde_wasm_bindgen::from_value(opts).map_err(js_err)?;
    let r = render::render_rgba(values, nx, ny, &opts);
    Ok(RenderedImage {
        rgba: r.rgba,
        lo: r.lo,
        hi: r.hi,
    })
}

/// `[min, max, mean]` per bin of `spectrum[start..end]`.
#[wasm_bindgen(js_name = spectrumEnvelope)]
pub fn spectrum_envelope(spectrum: &[f32], start: usize, end: usize, bins: usize) -> Vec<f32> {
    render::spectrum_envelope(spectrum, start, end, bins)
}

/// 256 RGB triples (768 bytes) for a colormap name.
#[wasm_bindgen(js_name = colormapLut)]
pub fn colormap_lut(name: JsValue) -> Result<Vec<u8>, JsError> {
    let cmap: Colormap = serde_wasm_bindgen::from_value(name).map_err(js_err)?;
    Ok(render::lut(cmap).into_iter().flatten().collect())
}

/// Photometric inclination in degrees from an axis ratio b/a.
#[wasm_bindgen(js_name = inclinationFromAxisRatio)]
pub fn inclination_from_q(q: f64) -> f64 {
    inclination_from_axis_ratio(q)
}
