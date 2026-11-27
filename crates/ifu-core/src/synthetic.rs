//! Synthetic MaNGA-like cubes of a rotating gas disk with known geometry.
//!
//! The velocity field is computed directly in 3D from a spin vector (not
//! from the fit's own parameterisation), so recovering it is an independent
//! check of the analysis conventions.

use crate::cosmology::C_KMS;
use crate::cube::{Cube, CubeMeta, MANGA_DONOTUSE, Wcs};
use crate::fits::Value;
use crate::fits::write::{FitsWriter, ImageData};
use crate::kinematics::velocity_map::{HALPHA, NII_6549, NII_6585, NII_RATIO};

#[derive(Debug, Clone, PartialEq)]
pub struct SyntheticDisk {
    pub nx: usize,
    pub ny: usize,
    /// First wavelength in Å and log10 step per channel.
    pub wave_start: f64,
    pub log_step: f64,
    pub nchan: usize,
    pub z: f64,
    /// Rotation center, 0-based pixels.
    pub center_px: [f64; 2],
    /// Unit angular-momentum vector in (East, North, toward observer).
    pub spin: [f64; 3],
    pub vsys: f64,
    pub vmax: f64,
    pub turnover_arcsec: f64,
    pub sigma_kms: f64,
    /// Hα peak amplitude at the center (flux units).
    pub ha_peak: f64,
    /// [N II] 6585 peak relative to Hα.
    pub nii_to_ha: f64,
    pub continuum: f64,
    pub scale_length_arcsec: f64,
    pub noise: f64,
    pub pixel_scale_arcsec: f64,
    pub seed: u64,
}

impl Default for SyntheticDisk {
    fn default() -> Self {
        let wave_start = 6300.0;
        let log_step = 1e-4;
        Self {
            nx: 34,
            ny: 34,
            wave_start,
            log_step,
            nchan: ((6900.0f64 / wave_start).log10() / log_step) as usize,
            z: 0.03,
            center_px: [16.5, 16.5],
            spin: [0.5, -0.3, 0.8124],
            vsys: 15.0,
            vmax: 210.0,
            turnover_arcsec: 2.5,
            sigma_kms: 80.0,
            ha_peak: 3.0,
            nii_to_ha: 0.35,
            continuum: 1.0,
            scale_length_arcsec: 5.0,
            noise: 0.05,
            pixel_scale_arcsec: 0.5,
            seed: 1,
        }
    }
}

struct Arrays {
    flux: Vec<f32>,
    ivar: Vec<f32>,
    mask: Vec<i32>,
    wave: Vec<f64>,
    image: Vec<f32>,
    wcs: Wcs,
}

impl SyntheticDisk {
    pub fn wcs(&self) -> Wcs {
        let s = self.pixel_scale_arcsec / 3600.0;
        Wcs {
            crpix: [(self.nx as f64 + 1.0) / 2.0, (self.ny as f64 + 1.0) / 2.0],
            crval: [180.0, 30.0],
            cd: [[-s, 0.0], [0.0, s]],
        }
    }

    /// True line-of-sight velocity (km/s, receding positive) and disk-plane
    /// radius (arcsec) at a sky offset from the center.
    pub fn true_velocity(&self, east: f64, north: f64) -> (f64, f64) {
        let l = self.spin;
        let norm = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        let l = [l[0] / norm, l[1] / norm, l[2] / norm];
        // Point of the disk plane (L·P = 0) on this line of sight.
        let zc = -(l[0] * east + l[1] * north) / l[2];
        let p = [east, north, zc];
        let r = (east * east + north * north + zc * zc).sqrt();
        if r < 1e-12 {
            return (self.vsys, 0.0);
        }
        let speed = self.vmax * std::f64::consts::FRAC_2_PI * (r / self.turnover_arcsec).atan();
        // Tangential direction L × P / |P|; z component of velocity.
        let vz = speed * (l[0] * p[1] - l[1] * p[0]) / r;
        // Moving toward −z (away from the observer) is receding.
        (self.vsys - vz, r)
    }

    fn arrays(&self) -> Arrays {
        let (nx, ny, nc) = (self.nx, self.ny, self.nchan);
        let wcs = self.wcs();
        let wave: Vec<f64> = (0..nc)
            .map(|i| self.wave_start * 10f64.powf(i as f64 * self.log_step))
            .collect();
        let mut rng = Rng::new(self.seed);
        let plane = nx * ny;
        let mut flux = vec![0f32; plane * nc];
        let mut ivar = vec![0f32; plane * nc];
        let mut mask = vec![0i32; plane * nc];
        let mut image = vec![f32::NAN; plane];
        let [c0e, c0n] = wcs.offset_arcsec(self.center_px[0], self.center_px[1]);
        // Circular footprint centered in the field, like a fiber bundle.
        let fx = (nx as f64 - 1.0) / 2.0;
        let fy = (ny as f64 - 1.0) / 2.0;
        let radius = fx.min(fy) - 0.5;
        let iv = (1.0 / (self.noise * self.noise)) as f32;
        for y in 0..ny {
            for x in 0..nx {
                let p = y * nx + x;
                let inside = (x as f64 - fx).hypot(y as f64 - fy) <= radius;
                if !inside {
                    for c in 0..nc {
                        mask[c * plane + p] = MANGA_DONOTUSE as i32;
                    }
                    continue;
                }
                let [e, n] = wcs.offset_arcsec(x as f64, y as f64);
                let (v, r) = self.true_velocity(e - c0e, n - c0n);
                let sb = (-r / self.scale_length_arcsec).exp();
                image[p] = (self.continuum * sb) as f32;
                let shift = (1.0 + self.z) * (1.0 + v / C_KMS);
                let lines = [
                    (HALPHA * shift, 1.0),
                    (NII_6585 * shift, self.nii_to_ha),
                    (NII_6549 * shift, self.nii_to_ha / NII_RATIO),
                ];
                for (c, &l) in wave.iter().enumerate() {
                    let mut f = self.continuum * sb;
                    for (mu, rel) in lines {
                        let s = mu * self.sigma_kms / C_KMS;
                        let t = (l - mu) / s;
                        f += self.ha_peak * rel * sb * (-0.5 * t * t).exp();
                    }
                    f += self.noise * rng.normal();
                    flux[c * plane + p] = f as f32;
                    ivar[c * plane + p] = iv;
                }
            }
        }
        Arrays {
            flux,
            ivar,
            mask,
            wave,
            image,
            wcs,
        }
    }

    pub fn build(&self) -> Cube {
        let a = self.arrays();
        let good = a
            .mask
            .iter()
            .map(|&m| u8::from(m as u64 & MANGA_DONOTUSE == 0))
            .collect();
        Cube::from_parts(
            [self.nx, self.ny, self.nchan],
            a.flux,
            a.ivar,
            good,
            a.wave,
            a.wcs,
            CubeMeta {
                plateifu: "synthetic".into(),
                flux_unit: "1E-17 erg/s/cm^2/Ang/spaxel".into(),
                ..CubeMeta::default()
            },
            Some(a.image),
        )
        .expect("synthetic arrays are consistent")
    }

    /// Serialise as an uncompressed MaNGA-style LOGCUBE FITS file.
    pub fn to_logcube_fits(&self, plateifu: &str) -> Vec<u8> {
        let a = self.arrays();
        let axes = [self.nx, self.ny, self.nchan];
        let wcs_cards = [
            ("CRPIX1", Value::Float(a.wcs.crpix[0])),
            ("CRPIX2", Value::Float(a.wcs.crpix[1])),
            ("CRVAL1", Value::Float(a.wcs.crval[0])),
            ("CRVAL2", Value::Float(a.wcs.crval[1])),
            ("CD1_1", Value::Float(a.wcs.cd[0][0])),
            ("CD2_2", Value::Float(a.wcs.cd[1][1])),
            ("CTYPE1", Value::Str("RA---TAN".into())),
            ("CTYPE2", Value::Str("DEC--TAN".into())),
            ("BUNIT", Value::Str("1E-17 erg/s/cm^2/Ang/spaxel".into())),
        ];
        let mut w = FitsWriter::new();
        w.primary(&[
            ("PLATEIFU", Value::Str(plateifu.into())),
            ("MANGAID", Value::Str("synthetic".into())),
            ("OBJRA", Value::Float(a.wcs.crval[0])),
            ("OBJDEC", Value::Float(a.wcs.crval[1])),
            ("VERSDRP3", Value::Str("synthetic".into())),
        ]);
        w.image("FLUX", &axes, ImageData::F32(&a.flux), &wcs_cards);
        w.image("IVAR", &axes, ImageData::F32(&a.ivar), &[]);
        w.image("MASK", &axes, ImageData::I32(&a.mask), &[]);
        w.image("WAVE", &[self.nchan], ImageData::F64(&a.wave), &[]);
        let rimg: Vec<f32> = a
            .image
            .iter()
            .map(|v| if v.is_nan() { 0.0 } else { *v })
            .collect();
        w.image("RIMG", &[self.nx, self.ny], ImageData::F32(&rimg), &[]);
        w.into_bytes()
    }
}

/// Small deterministic RNG (SplitMix64 + Box–Muller) for reproducible noise.
pub struct Rng {
    state: u64,
    spare: Option<f64>,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed,
            spare: None,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in (0, 1).
    fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// Standard normal deviate.
    pub fn normal(&mut self) -> f64 {
        if let Some(s) = self.spare.take() {
            return s;
        }
        let (u, v) = (self.uniform(), self.uniform());
        let r = (-2.0 * u.ln()).sqrt();
        let t = 2.0 * std::f64::consts::PI * v;
        self.spare = Some(r * t.sin());
        r * t.cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_round_trip_matches_build() {
        let disk = SyntheticDisk {
            nx: 12,
            ny: 10,
            ..SyntheticDisk::default()
        };
        let direct = disk.build();
        let loaded = Cube::from_logcube_bytes(&disk.to_logcube_fits("1-2")).unwrap();
        assert_eq!((loaded.nx, loaded.ny, loaded.nchan), (12, 10, disk.nchan));
        assert_eq!(loaded.meta.plateifu, "1-2");
        assert_eq!(loaded.wavelengths(), direct.wavelengths());
        assert_eq!(loaded.wcs, direct.wcs);
        assert_eq!(loaded.integrated_spectrum(), direct.integrated_spectrum());
        // The corner is outside the circular footprint.
        assert!(loaded.flux_at(0, 0, 0).is_none());
        assert!(loaded.flux_at(6, 5, 0).is_some());
    }

    #[test]
    fn velocity_field_is_antisymmetric() {
        let d = SyntheticDisk::default();
        let (a, _) = d.true_velocity(2.0, 1.0);
        let (b, _) = d.true_velocity(-2.0, -1.0);
        assert!(((a - d.vsys) + (b - d.vsys)).abs() < 1e-9);
    }

    #[test]
    fn normal_deviates_look_normal() {
        let mut r = Rng::new(3);
        let xs: Vec<f64> = (0..20000).map(|_| r.normal()).collect();
        let mean = xs.iter().sum::<f64>() / xs.len() as f64;
        let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / xs.len() as f64;
        assert!(mean.abs() < 0.03 && (var - 1.0).abs() < 0.05);
    }
}
