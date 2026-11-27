//! Hα line-of-sight velocity map: one emission-line fit per spaxel.

use serde::{Deserialize, Serialize};

use crate::cosmology::C_KMS;
use crate::cube::Cube;
use crate::fit::{LmConfig, linalg::weighted_lstsq, minimize};
use crate::{Error, Result};

/// Vacuum rest wavelengths in Å (MaNGA spectra are in vacuum).
pub const HALPHA: f64 = 6564.61;
pub const NII_6549: f64 = 6549.86;
pub const NII_6585: f64 = 6585.27;
/// Fixed [N II] 6585/6549 flux ratio from atomic physics.
pub const NII_RATIO: f64 = 3.0;

/// Continuum sidebands and the line window, in rest-frame Å.
const SIDEBANDS: [(f64, f64); 2] = [(6480.0, 6525.0), (6610.0, 6650.0)];
const WINDOW: (f64, f64) = (6525.0, 6610.0);
/// Velocities searched, in km/s relative to the systemic redshift.
const V_MAX_SEARCH: f64 = 500.0;
const V_GRID_STEP: f64 = 20.0;
const SIGMA_START: f64 = 100.0;
const SIGMA_BOUNDS: (f64, f64) = (20.0, 600.0);

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VelocityMapOpts {
    /// Systemic redshift of the galaxy (from the catalog).
    pub z: f64,
    /// Minimum Hα amplitude signal-to-noise for a spaxel to count.
    pub snr_min: f64,
}

/// Per-spaxel results, each `[y][x]`, NaN where the fit was rejected.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VelocityMap {
    pub nx: usize,
    pub ny: usize,
    /// Line-of-sight velocity relative to the systemic redshift, km/s.
    /// Positive is receding.
    pub velocity: Vec<f32>,
    pub velocity_err: Vec<f32>,
    /// Line width (σ, including instrumental broadening), km/s.
    pub sigma: Vec<f32>,
    /// Hα line flux in the cube's flux units × Å.
    pub ha_flux: Vec<f32>,
    pub snr: Vec<f32>,
    pub n_valid: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineFit {
    pub velocity: f64,
    pub velocity_err: f64,
    pub sigma: f64,
    pub ha_flux: f64,
    pub snr: f64,
}

/// Fit Hα + [N II] in every spaxel of the cube.
pub fn velocity_map(cube: &Cube, opts: &VelocityMapOpts) -> Result<VelocityMap> {
    let wave = cube.wavelengths();
    let zp = 1.0 + opts.z;
    let need = (SIDEBANDS[0].0 * zp, SIDEBANDS[1].1 * zp);
    let (first, last) = (wave[0], wave[wave.len() - 1]);
    if !(opts.z > -0.01 && need.0 >= first && need.1 <= last) {
        return Err(Error::Input(format!(
            "Hα at z = {:.4} ({:.0} Å) is outside the cube's {:.0}–{:.0} Å range",
            opts.z,
            HALPHA * zp,
            first,
            last
        )));
    }
    let channels = |lo: f64, hi: f64| -> Vec<usize> {
        (0..wave.len())
            .filter(|&i| wave[i] >= lo * zp && wave[i] <= hi * zp)
            .collect()
    };
    let side: Vec<usize> = SIDEBANDS
        .iter()
        .flat_map(|&(lo, hi)| channels(lo, hi))
        .collect();
    let line = channels(WINDOW.0, WINDOW.1);
    let (nx, ny) = (cube.nx, cube.ny);
    let n = nx * ny;
    let mut out = VelocityMap {
        nx,
        ny,
        velocity: vec![f32::NAN; n],
        velocity_err: vec![f32::NAN; n],
        sigma: vec![f32::NAN; n],
        ha_flux: vec![f32::NAN; n],
        snr: vec![f32::NAN; n],
        n_valid: 0,
    };
    let mut spectrum = Spectrum::default();
    for y in 0..ny {
        for x in 0..nx {
            spectrum.collect(cube, x, y, &side, &line);
            let Some(fit) = fit_spectrum(&spectrum, opts.z) else {
                continue;
            };
            if fit.snr < opts.snr_min {
                continue;
            }
            let i = y * nx + x;
            out.velocity[i] = fit.velocity as f32;
            out.velocity_err[i] = fit.velocity_err as f32;
            out.sigma[i] = fit.sigma as f32;
            out.ha_flux[i] = fit.ha_flux as f32;
            out.snr[i] = fit.snr as f32;
            out.n_valid += 1;
        }
    }
    Ok(out)
}

/// The good pixels of one spaxel around Hα, reused across spaxels.
#[derive(Default)]
pub struct Spectrum {
    side: (Vec<f64>, Vec<f64>, Vec<f64>),
    line: (Vec<f64>, Vec<f64>, Vec<f64>),
}

impl Spectrum {
    fn collect(&mut self, cube: &Cube, x: usize, y: usize, side: &[usize], line: &[usize]) {
        let wave = cube.wavelengths();
        let fill = |dst: &mut (Vec<f64>, Vec<f64>, Vec<f64>), chans: &[usize]| {
            dst.0.clear();
            dst.1.clear();
            dst.2.clear();
            for &c in chans {
                if let Some((f, iv)) = cube.flux_at(x, y, c) {
                    dst.0.push(wave[c]);
                    dst.1.push(f as f64);
                    dst.2.push(iv as f64);
                }
            }
        };
        fill(&mut self.side, side);
        fill(&mut self.line, line);
    }
}

fn gauss(l: f64, mu: f64, s: f64) -> f64 {
    let t = (l - mu) / s;
    (-0.5 * t * t).exp()
}

/// Model components at velocity `v` and width `sigma` (km/s): the Hα
/// profile and the [N II] doublet profile (6585 at unit peak).
fn profiles(l: f64, z: f64, v: f64, sigma: f64) -> (f64, f64) {
    let shift = (1.0 + z) * (1.0 + v / C_KMS);
    let (ha, a, b) = (HALPHA * shift, NII_6549 * shift, NII_6585 * shift);
    let s = |mu: f64| mu * sigma / C_KMS;
    (
        gauss(l, ha, s(ha)),
        gauss(l, b, s(b)) + gauss(l, a, s(a)) / NII_RATIO,
    )
}

/// Fit one spaxel. Returns `None` when there is not enough data or no
/// positive Hα solution.
pub fn fit_spectrum(sp: &Spectrum, z: f64) -> Option<LineFit> {
    let (sl, sf, sw) = &sp.side;
    let (ll, lf, lw) = &sp.line;
    if sl.len() < 6 || ll.len() < 15 {
        return None;
    }
    // Linear continuum from the sidebands.
    let center = HALPHA * (1.0 + z);
    let ones = vec![1.0; sl.len()];
    let dx: Vec<f64> = sl.iter().map(|l| l - center).collect();
    let (cont, _) = weighted_lstsq(&[&ones, &dx], sf, sw)?;
    let y: Vec<f64> = ll
        .iter()
        .zip(lf)
        .map(|(l, f)| f - cont[0] - cont[1] * (l - center))
        .collect();

    // Coarse velocity grid with linear amplitudes at a fixed width.
    let mut best: Option<(f64, f64, f64, f64)> = None; // (χ², v, a, b)
    let steps = (2.0 * V_MAX_SEARCH / V_GRID_STEP).round() as usize;
    let mut g1 = vec![0.0; ll.len()];
    let mut g2 = vec![0.0; ll.len()];
    for k in 0..=steps {
        let v = -V_MAX_SEARCH + k as f64 * V_GRID_STEP;
        for (i, &l) in ll.iter().enumerate() {
            (g1[i], g2[i]) = profiles(l, z, v, SIGMA_START);
        }
        let Some((c, _)) = weighted_lstsq(&[&g1, &g2], &y, lw) else {
            continue;
        };
        if c[0] <= 0.0 {
            continue;
        }
        let b = c[1].max(0.0);
        let chi2: f64 = (0..ll.len())
            .map(|i| {
                let r = y[i] - c[0] * g1[i] - b * g2[i];
                lw[i] * r * r
            })
            .sum();
        if best.is_none_or(|(bc, ..)| chi2 < bc) {
            best = Some((chi2, v, c[0], b));
        }
    }
    let (_, v0, a0, b0) = best?;

    // Refine all four parameters.
    let sqrt_w: Vec<f64> = lw.iter().map(|w| w.sqrt()).collect();
    let residuals = |p: &[f64], r: &mut [f64]| {
        for (i, &l) in ll.iter().enumerate() {
            let (h, n) = profiles(l, z, p[2], p[3]);
            r[i] = (y[i] - p[0] * h - p[1] * n) * sqrt_w[i];
        }
    };
    let mut cfg = LmConfig::new(4);
    cfg.lower = vec![0.0, 0.0, -V_MAX_SEARCH - 100.0, SIGMA_BOUNDS.0];
    cfg.upper = vec![
        f64::INFINITY,
        f64::INFINITY,
        V_MAX_SEARCH + 100.0,
        SIGMA_BOUNDS.1,
    ];
    cfg.max_iterations = 50;
    cfg.tolerance = 1e-8;
    let fit = minimize(residuals, &[a0, b0, v0, SIGMA_START], ll.len(), &cfg);
    let cov = fit.covariance?;
    let dof = (ll.len() as f64 - 4.0).max(1.0);
    let scale = (fit.chi2 / dof).max(1.0);
    let [a, _, v, sigma] = fit.params[..] else {
        return None;
    };
    let a_err = (cov[0] * scale).sqrt();
    let v_err = (cov[2 * 4 + 2] * scale).sqrt();
    let at_bound = sigma <= SIGMA_BOUNDS.0 * 1.01
        || sigma >= SIGMA_BOUNDS.1 * 0.99
        || v.abs() >= V_MAX_SEARCH + 99.0;
    if !(a > 0.0 && a_err.is_finite() && v_err.is_finite()) || at_bound {
        return None;
    }
    let s_lambda = HALPHA * (1.0 + z) * sigma / C_KMS;
    Some(LineFit {
        velocity: v,
        velocity_err: v_err,
        sigma,
        ha_flux: a * s_lambda * (2.0 * std::f64::consts::PI).sqrt(),
        snr: a / a_err,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(v: f64, sigma: f64, amp: f64, noise: f64, seed: u64) -> Spectrum {
        let z = 0.03;
        let mut rng = crate::synthetic::Rng::new(seed);
        let mut sp = Spectrum::default();
        let mut l = 6400.0;
        while l < 6900.0 {
            let (h, n) = profiles(l, z, v, sigma);
            let f = 2.0 + 0.001 * (l - 6700.0) + amp * h + 0.4 * amp * n + noise * rng.normal();
            let rest = l / (1.0 + z);
            let target = if (WINDOW.0..=WINDOW.1).contains(&rest) {
                Some(&mut sp.line)
            } else if SIDEBANDS.iter().any(|&(a, b)| (a..=b).contains(&rest)) {
                Some(&mut sp.side)
            } else {
                None
            };
            if let Some(t) = target {
                t.0.push(l);
                t.1.push(f);
                t.2.push(1.0 / (noise * noise));
            }
            l *= 1.0 + 1e-4 * std::f64::consts::LN_10; // MaNGA log-λ step
        }
        sp
    }

    #[test]
    fn recovers_velocity_and_width() {
        for (v, sigma) in [(0.0, 90.0), (-237.0, 70.0), (312.0, 150.0)] {
            let sp = synthetic(v, sigma, 5.0, 0.1, 7);
            let fit = fit_spectrum(&sp, 0.03).unwrap();
            assert!((fit.velocity - v).abs() < 3.0, "v {v}: {fit:?}");
            assert!(
                (fit.sigma - sigma).abs() < 0.1 * sigma,
                "σ {sigma}: {fit:?}"
            );
            assert!(fit.snr > 20.0);
            assert!(fit.velocity_err < 5.0);
        }
    }

    #[test]
    fn noise_only_has_low_snr() {
        let sp = synthetic(0.0, 90.0, 0.0, 0.1, 11);
        if let Some(fit) = fit_spectrum(&sp, 0.03) {
            assert!(fit.snr < 4.0, "{fit:?}");
        }
    }
}
