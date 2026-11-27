//! The in-memory IFU datacube and the MaNGA LOGCUBE loader.

use serde::Serialize;

use crate::fits::{Hdu, HduData, Header, Keep, StreamReader};
use crate::{Error, Result};

/// MANGA_DRP3PIXMASK bit 10: the pixel should not be used for science.
pub const MANGA_DONOTUSE: u64 = 1 << 10;

/// Linear spatial WCS of a cube (TAN projection, small-field approximation).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Wcs {
    /// Reference pixel, 1-based FITS convention.
    pub crpix: [f64; 2],
    /// RA, Dec of the reference pixel in degrees.
    pub crval: [f64; 2],
    /// CD matrix in degrees per pixel: `[[CD1_1, CD1_2], [CD2_1, CD2_2]]`.
    pub cd: [[f64; 2]; 2],
}

impl Wcs {
    pub fn from_header(h: &Header) -> Result<Self> {
        let get = |k: &str| {
            h.get_f64(k)
                .ok_or_else(|| Error::Format(format!("missing WCS keyword {k}")))
        };
        let cd = if h.get("CD1_1").is_some() {
            [
                [get("CD1_1")?, h.get_f64("CD1_2").unwrap_or(0.0)],
                [h.get_f64("CD2_1").unwrap_or(0.0), get("CD2_2")?],
            ]
        } else {
            let (c1, c2) = (get("CDELT1")?, get("CDELT2")?);
            let pc = |k: &str, d: f64| h.get_f64(k).unwrap_or(d);
            [
                [c1 * pc("PC1_1", 1.0), c1 * pc("PC1_2", 0.0)],
                [c2 * pc("PC2_1", 0.0), c2 * pc("PC2_2", 1.0)],
            ]
        };
        Ok(Self {
            crpix: [get("CRPIX1")?, get("CRPIX2")?],
            crval: [get("CRVAL1")?, get("CRVAL2")?],
            cd,
        })
    }

    /// Pixel scale in arcsec per pixel (geometric mean of the axes).
    pub fn pixel_scale_arcsec(&self) -> f64 {
        let det = self.cd[0][0] * self.cd[1][1] - self.cd[0][1] * self.cd[1][0];
        det.abs().sqrt() * 3600.0
    }

    /// Sky offset (East, North) in arcsec of 0-based pixel `(x, y)` from the
    /// reference pixel. With the usual negative CD1_1, East is toward −x.
    pub fn offset_arcsec(&self, x: f64, y: f64) -> [f64; 2] {
        let dx = x + 1.0 - self.crpix[0];
        let dy = y + 1.0 - self.crpix[1];
        [
            (self.cd[0][0] * dx + self.cd[0][1] * dy) * 3600.0,
            (self.cd[1][0] * dx + self.cd[1][1] * dy) * 3600.0,
        ]
    }

    /// Inverse of [`offset_arcsec`](Self::offset_arcsec).
    pub fn pixel_from_offset(&self, east: f64, north: f64) -> [f64; 2] {
        let [[a, b], [c, d]] = self.cd;
        let det = a * d - b * c;
        let (e, n) = (east / 3600.0, north / 3600.0);
        let dx = (d * e - b * n) / det;
        let dy = (-c * e + a * n) / det;
        [dx + self.crpix[0] - 1.0, dy + self.crpix[1] - 1.0]
    }

    /// Approximate RA, Dec (degrees) of a 0-based pixel. Accurate to well
    /// under a spaxel over an IFU's ~1′ field.
    pub fn radec(&self, x: f64, y: f64) -> [f64; 2] {
        let [e, n] = self.offset_arcsec(x, y);
        let dec = self.crval[1] + n / 3600.0;
        let ra = self.crval[0] + e / 3600.0 / self.crval[1].to_radians().cos();
        [ra.rem_euclid(360.0), dec]
    }
}

/// Descriptive metadata read from the cube headers.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CubeMeta {
    pub plateifu: String,
    pub mangaid: String,
    pub object_ra: Option<f64>,
    pub object_dec: Option<f64>,
    pub flux_unit: String,
    pub drp_version: String,
}

/// An IFU datacube: `nx × ny` spaxels by `nchan` wavelength channels.
///
/// Arrays are stored channel-major (`[chan][y][x]`, FITS order), so one
/// channel's image is contiguous.
#[derive(Debug, Clone)]
pub struct Cube {
    pub nx: usize,
    pub ny: usize,
    pub nchan: usize,
    flux: Vec<f32>,
    ivar: Vec<f32>,
    /// 1 where the pixel is usable, 0 otherwise.
    good: Vec<u8>,
    /// Channel wavelengths in Å (vacuum for MaNGA).
    wave: Vec<f64>,
    pub wcs: Wcs,
    pub meta: CubeMeta,
    /// A broadband image of the field (r-band for MaNGA), `[y][x]`.
    image: Vec<f32>,
    integrated: Vec<f32>,
}

impl Cube {
    #[allow(clippy::too_many_arguments)]
    /// Assemble a cube from its arrays. Pixels are marked bad where the
    /// given mask says so, where `ivar <= 0`, or where flux is not finite.
    pub fn from_parts(
        dims: [usize; 3],
        flux: Vec<f32>,
        ivar: Vec<f32>,
        mut good: Vec<u8>,
        wave: Vec<f64>,
        wcs: Wcs,
        meta: CubeMeta,
        image: Option<Vec<f32>>,
    ) -> Result<Self> {
        let [nx, ny, nchan] = dims;
        let n = nx * ny * nchan;
        if nx == 0 || ny == 0 || nchan == 0 {
            return Err(Error::Format("cube has an empty axis".into()));
        }
        if flux.len() != n || ivar.len() != n || good.len() != n {
            return Err(Error::Format(format!(
                "array sizes do not match {nx}×{ny}×{nchan}"
            )));
        }
        if wave.len() != nchan {
            return Err(Error::Format(format!(
                "WAVE has {} entries but the cube has {nchan} channels",
                wave.len()
            )));
        }
        for i in 0..n {
            if !(ivar[i] > 0.0 && flux[i].is_finite()) {
                good[i] = 0;
            }
        }
        let mut cube = Self {
            nx,
            ny,
            nchan,
            flux,
            ivar,
            good,
            wave,
            wcs,
            meta,
            image: Vec::new(),
            integrated: Vec::new(),
        };
        cube.integrated = cube.compute_integrated();
        cube.image = match image {
            Some(img) if img.len() == nx * ny => img,
            _ => cube.white_light_image(),
        };
        Ok(cube)
    }

    /// Selector for [`StreamReader`] that keeps only the LOGCUBE HDUs we use.
    pub fn logcube_selector(_index: usize, header: &Header) -> Keep {
        match header.extname() {
            Some("FLUX" | "IVAR" | "RIMG") => Keep::F32,
            Some("MASK") => Keep::GoodIfClear(MANGA_DONOTUSE),
            Some("WAVE") => Keep::F64,
            _ => Keep::Skip,
        }
    }

    /// A streaming reader set up for a MaNGA LOGCUBE.
    pub fn logcube_reader() -> StreamReader<fn(usize, &Header) -> Keep> {
        StreamReader::new(Self::logcube_selector as fn(usize, &Header) -> Keep)
    }

    /// Load an uncompressed MaNGA LOGCUBE held in memory.
    pub fn from_logcube_bytes(bytes: &[u8]) -> Result<Self> {
        let mut r = Self::logcube_reader();
        r.push(bytes)?;
        Self::from_logcube_hdus(r.finish()?)
    }

    /// Build a cube from the HDUs of a MaNGA LOGCUBE.
    pub fn from_logcube_hdus(hdus: Vec<Hdu>) -> Result<Self> {
        let mut flux = None;
        let mut ivar = None;
        let mut good = None;
        let mut wave = None;
        let mut image = None;
        let mut flux_header = None;
        let mut primary = Header::new();
        for (i, hdu) in hdus.into_iter().enumerate() {
            if i == 0 {
                primary = hdu.header.clone();
            }
            match (hdu.header.extname(), hdu.data) {
                (Some("FLUX"), HduData::F32(d)) => {
                    flux_header = Some(hdu.header);
                    flux = Some(d);
                }
                (Some("IVAR"), HduData::F32(d)) => ivar = Some(d),
                (Some("MASK"), HduData::Good(d)) => good = Some(d),
                (Some("WAVE"), HduData::F64(d)) => wave = Some(d),
                (Some("RIMG"), HduData::F32(d)) => image = Some(d),
                _ => {}
            }
        }
        let missing = |name: &str| Error::Format(format!("LOGCUBE has no {name} extension"));
        let fh = flux_header.ok_or_else(|| missing("FLUX"))?;
        let axes = fh.axes()?;
        let [nx, ny, nchan] = axes[..] else {
            return Err(Error::Format(format!(
                "FLUX has {} axes, expected 3",
                axes.len()
            )));
        };
        let flux = flux.ok_or_else(|| missing("FLUX"))?;
        let n = flux.len();
        let ivar = ivar.unwrap_or_else(|| vec![1.0; n]);
        let good = good.unwrap_or_else(|| vec![1; n]);
        let wave = wave.ok_or_else(|| missing("WAVE"))?;
        let str_of = |h: &Header, k: &str| h.get_str(k).unwrap_or("").to_string();
        let meta = CubeMeta {
            plateifu: str_of(&primary, "PLATEIFU"),
            mangaid: str_of(&primary, "MANGAID"),
            object_ra: primary.get_f64("OBJRA"),
            object_dec: primary.get_f64("OBJDEC"),
            flux_unit: fh
                .get_str("BUNIT")
                .unwrap_or("1E-17 erg/s/cm^2/Ang/spaxel")
                .to_string(),
            drp_version: str_of(&primary, "VERSDRP3"),
        };
        Self::from_parts(
            [nx, ny, nchan],
            flux,
            ivar,
            good,
            wave,
            Wcs::from_header(&fh)?,
            meta,
            image,
        )
    }

    #[inline]
    fn idx(&self, x: usize, y: usize, ch: usize) -> usize {
        (ch * self.ny + y) * self.nx + x
    }

    pub fn wavelengths(&self) -> &[f64] {
        &self.wave
    }

    /// Flux at a pixel, or `None` if the pixel is bad.
    pub fn flux_at(&self, x: usize, y: usize, ch: usize) -> Option<(f32, f32)> {
        let i = self.idx(x, y, ch);
        (self.good[i] == 1).then(|| (self.flux[i], self.ivar[i]))
    }

    /// The broadband image, `[y][x]`, NaN where no data.
    pub fn image(&self) -> &[f32] {
        &self.image
    }

    /// Sum over good spaxels for each channel.
    pub fn integrated_spectrum(&self) -> &[f32] {
        &self.integrated
    }

    fn compute_integrated(&self) -> Vec<f32> {
        let plane = self.nx * self.ny;
        (0..self.nchan)
            .map(|ch| {
                let s = ch * plane;
                let sum: f64 = (s..s + plane)
                    .filter(|&i| self.good[i] == 1)
                    .map(|i| self.flux[i] as f64)
                    .sum();
                sum as f32
            })
            .collect()
    }

    /// Mean of good spaxels over all channels, NaN where never good.
    fn white_light_image(&self) -> Vec<f32> {
        let plane = self.nx * self.ny;
        let mut sum = vec![0f64; plane];
        let mut count = vec![0u32; plane];
        for ch in 0..self.nchan {
            for p in 0..plane {
                let i = ch * plane + p;
                if self.good[i] == 1 {
                    sum[p] += self.flux[i] as f64;
                    count[p] += 1;
                }
            }
        }
        sum.iter()
            .zip(&count)
            .map(|(&s, &c)| {
                if c > 0 {
                    (s / c as f64) as f32
                } else {
                    f32::NAN
                }
            })
            .collect()
    }

    /// Image of one channel, or the mean over channels `ch ± window`, as
    /// `[y][x]` with NaN where no good pixel contributes.
    pub fn slice(&self, ch: usize, window: usize) -> Vec<f32> {
        let plane = self.nx * self.ny;
        let ch = ch.min(self.nchan - 1);
        let lo = ch.saturating_sub(window);
        let hi = (ch + window).min(self.nchan - 1);
        let mut sum = vec![0f64; plane];
        let mut count = vec![0u32; plane];
        for c in lo..=hi {
            let base = c * plane;
            for p in 0..plane {
                if self.good[base + p] == 1 {
                    sum[p] += self.flux[base + p] as f64;
                    count[p] += 1;
                }
            }
        }
        sum.iter()
            .zip(&count)
            .map(|(&s, &n)| {
                if n > 0 {
                    (s / n as f64) as f32
                } else {
                    f32::NAN
                }
            })
            .collect()
    }

    /// Spectrum of one spaxel, NaN where bad.
    pub fn spaxel_spectrum(&self, x: usize, y: usize) -> Vec<f32> {
        (0..self.nchan)
            .map(|ch| self.flux_at(x, y, ch).map_or(f32::NAN, |(f, _)| f))
            .collect()
    }

    /// Fractional channel index of a wavelength (clamped to the cube's range).
    pub fn channel_of(&self, lambda: f64) -> f64 {
        channel_of(&self.wave, lambda)
    }
}

/// Fractional index of `lambda` in a monotonically increasing grid.
pub fn channel_of(wave: &[f64], lambda: f64) -> f64 {
    let n = wave.len();
    if n < 2 || lambda <= wave[0] {
        return 0.0;
    }
    if lambda >= wave[n - 1] {
        return (n - 1) as f64;
    }
    let hi = wave.partition_point(|&w| w < lambda);
    let lo = hi - 1;
    lo as f64 + (lambda - wave[lo]) / (wave[hi] - wave[lo])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wcs() -> Wcs {
        Wcs {
            crpix: [3.0, 3.0],
            crval: [150.0, 30.0],
            cd: [[-0.5 / 3600.0, 0.0], [0.0, 0.5 / 3600.0]],
        }
    }

    #[test]
    fn wcs_offsets_round_trip() {
        let w = wcs();
        assert!((w.pixel_scale_arcsec() - 0.5).abs() < 1e-12);
        // Pixel (2, 2) is CRPIX (3, 3) in 1-based terms.
        assert_eq!(w.offset_arcsec(2.0, 2.0), [0.0, 0.0]);
        // +x is West (negative East), +y is North.
        assert_eq!(w.offset_arcsec(4.0, 2.0), [-1.0, 0.0]);
        assert_eq!(w.offset_arcsec(2.0, 3.0), [0.0, 0.5]);
        let p = w.pixel_from_offset(1.3, -0.7);
        let back = w.offset_arcsec(p[0], p[1]);
        assert!((back[0] - 1.3).abs() < 1e-9 && (back[1] + 0.7).abs() < 1e-9);
        // 1″ East at Dec 30° is 1/cos(30°) arcsec of RA.
        let [ra, _] = w.radec(0.0, 2.0);
        assert!(((ra - 150.0) * 3600.0 - 1.0 / 30f64.to_radians().cos()).abs() < 1e-6);
    }

    fn tiny_cube() -> Cube {
        let (nx, ny, nc) = (2, 2, 3);
        let flux: Vec<f32> = (0..12).map(|i| i as f32).collect();
        let mut ivar = vec![1.0; 12];
        ivar[5] = 0.0; // (x=1, y=0, ch=1) bad
        let mut good = vec![1; 12];
        good[0] = 0; // (0,0,0) masked
        let wave = vec![5000.0, 5001.0, 5002.0];
        Cube::from_parts(
            [nx, ny, nc],
            flux,
            ivar,
            good,
            wave,
            wcs(),
            CubeMeta::default(),
            None,
        )
        .unwrap()
    }

    #[test]
    fn integrated_skips_bad_pixels() {
        let c = tiny_cube();
        // ch0: 1+2+3, ch1: 4+6+7 (5 bad), ch2: 8+9+10+11
        assert_eq!(c.integrated_spectrum(), &[6.0, 17.0, 38.0]);
    }

    #[test]
    fn slices_and_windows() {
        let c = tiny_cube();
        let s0 = c.slice(0, 0);
        assert!(s0[0].is_nan());
        assert_eq!(&s0[1..], &[1.0, 2.0, 3.0]);
        let s1 = c.slice(1, 1);
        // pixel 0: ch1, ch2 → (4+8)/2; pixel 1: ch0, ch2 → (1+9)/2
        assert_eq!(s1[0], 6.0);
        assert_eq!(s1[1], 5.0);
        assert!(c.spaxel_spectrum(1, 0)[1].is_nan());
        assert_eq!(c.image().len(), 4);
    }

    #[test]
    fn channel_lookup() {
        let w = [1.0, 2.0, 4.0];
        assert_eq!(channel_of(&w, 0.5), 0.0);
        assert_eq!(channel_of(&w, 3.0), 1.5);
        assert_eq!(channel_of(&w, 9.0), 2.0);
    }

    #[test]
    fn rejects_mismatched_sizes() {
        let r = Cube::from_parts(
            [2, 2, 2],
            vec![0.0; 8],
            vec![1.0; 8],
            vec![1; 8],
            vec![1.0],
            wcs(),
            CubeMeta::default(),
            None,
        );
        assert!(r.is_err());
    }
}
