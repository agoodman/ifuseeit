//! Thin tilted-disk fit to a velocity map: center, orientation, inclination
//! and rotation curve, plus the derived 3D geometry and angular speeds.
//!
//! Sky frame: unit vectors (ê_East, ê_North, ê_toward-observer). Position
//! angles are measured from North through East. A positive line-of-sight
//! velocity is receding.

use std::f64::consts::{FRAC_2_PI, PI};

use serde::{Deserialize, Serialize};

use super::velocity_map::{VelocityMap, VelocityMapOpts, velocity_map};
use crate::cosmology::{FlatLcdm, KM_PER_KPC, SECONDS_PER_MYR};
use crate::cube::Cube;
use crate::fit::{LmConfig, minimize};
use crate::{Error, Result};

/// Fewer usable spaxels than this and we don't attempt a fit.
pub const MIN_SPAXELS: usize = 30;
/// Below this inclination PA and V_max are poorly constrained.
pub const FACE_ON_DEG: f64 = 20.0;
/// Added in quadrature to per-spaxel velocity errors, km/s, so a few very
/// high-S/N spaxels can't dominate the fit.
const ERROR_FLOOR_KMS: f64 = 5.0;
/// Intrinsic disk thickness for the axis-ratio → inclination conversion.
const INTRINSIC_AXIS_RATIO: f64 = 0.2;
/// Width (arcsec) of the Gaussian prior on the rotation center around the
/// photometric center. Kinematic and photometric centers of disks agree to
/// about an arcsec; the prior only stops poorly matched fits from drifting
/// to the edge of the field.
const CENTER_PRIOR_ARCSEC: f64 = 3.0;
/// Fits worse than this (both conditions) get a "poorly described" note.
const POOR_FIT_CHI2: f64 = 5.0;
const POOR_FIT_RMS_KMS: f64 = 20.0;

/// How the inclination is constrained.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Inclination {
    /// Gaussian prior centred on the photometric inclination derived from
    /// `axis_ratio`.
    #[serde(rename_all = "camelCase")]
    Prior { sigma_deg: f64 },
    /// Constrained by kinematics alone.
    Free,
    #[serde(rename_all = "camelCase")]
    Fixed { deg: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationOpts {
    pub z: f64,
    pub snr_min: f64,
    pub inclination: Inclination,
    /// Photometric minor/major axis ratio b/a (catalog), for the prior and
    /// as a starting point.
    pub axis_ratio: Option<f64>,
    /// Photometric half-light radius in arcsec (catalog).
    pub effective_radius_arcsec: Option<f64>,
    /// Residuals beyond this many RMS are clipped before a second fit.
    pub clip_sigma: f64,
}

impl RotationOpts {
    pub fn new(z: f64) -> Self {
        Self {
            z,
            snr_min: 3.0,
            inclination: Inclination::Free,
            axis_ratio: None,
            effective_radius_arcsec: None,
            clip_sigma: 3.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FitStatus {
    Ok,
    LowSnr,
    TooFaceOn,
    NotConverged,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationResult {
    pub status: FitStatus,
    /// Plain-language explanation of the status.
    pub message: String,
    /// Caveats about specific numbers, in plain language.
    pub notes: Vec<String>,
    pub nx: usize,
    pub ny: usize,
    /// Hα velocity map, `[y][x]`, km/s, NaN where unusable.
    pub velocity: Vec<f32>,
    pub n_valid: usize,
    pub fit: Option<DiskFit>,
}

/// A value with its 1σ uncertainty.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Measured {
    pub value: f64,
    pub err: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskFit {
    /// Rotation center, 0-based pixel coordinates.
    pub center_px: [f64; 2],
    /// Rotation center as (East, North) offset in arcsec from the cube's
    /// reference pixel.
    pub center_offset_arcsec: [Measured; 2],
    pub center_radec: [f64; 2],
    /// Kinematic position angle of the receding half of the major axis,
    /// degrees East of North.
    pub pa_deg: Measured,
    pub inclination_deg: Measured,
    /// "prior", "free" or "fixed".
    pub inclination_source: String,
    pub inclination_prior_deg: Option<f64>,
    /// Systemic velocity relative to the catalog redshift, km/s.
    pub vsys_kms: Measured,
    /// Deprojected asymptotic rotation speed, km/s.
    pub vmax_kms: Measured,
    pub turnover_radius_arcsec: Measured,
    pub turnover_radius_kpc: f64,
    /// The two disk-plane normals consistent with the data (unit vectors in
    /// the sky frame, both pointing toward the observer). Which applies
    /// depends on which side of the disk is nearer, which a velocity map
    /// can't tell.
    pub normal_candidates: [[f64; 3]; 2],
    /// The two spin-axis (angular momentum) directions matching
    /// `normal_candidates`. Their sky projection is the same; the sign of
    /// the line-of-sight component differs.
    pub spin_candidates: [[f64; 3]; 2],
    /// Position angle of the spin axis projected on the sky, degrees E of N.
    pub spin_sky_pa_deg: f64,
    pub angular_diameter_distance_mpc: f64,
    pub kpc_per_arcsec: f64,
    /// Inner solid-body angular speed 2·V_max/(π·R_t).
    pub omega_inner_kms_per_kpc: f64,
    pub omega_inner_rad_per_s: f64,
    /// Rotation speed, angular speed and period at the effective radius.
    pub at_effective_radius: Option<AtRadius>,
    pub chi2_red: f64,
    pub residual_rms_kms: f64,
    pub n_used: usize,
    pub n_clipped: usize,
    pub converged: bool,
    /// Largest disk-plane radius with data, arcsec.
    pub max_radius_arcsec: f64,
    /// True when the data don't reach the flat part of the rotation curve.
    pub curve_still_rising: bool,
    /// Model velocity across the footprint and residual (data − model)
    /// where data were used, `[y][x]`, km/s.
    pub model: Vec<f32>,
    pub residual: Vec<f32>,
    pub overlay: Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtRadius {
    pub radius_arcsec: f64,
    pub radius_kpc: f64,
    pub v_kms: f64,
    pub omega_kms_per_kpc: f64,
    pub omega_rad_per_s: f64,
    pub period_myr: f64,
}

/// Geometry for drawing on the slice view, in 0-based pixel coordinates.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlay {
    pub center_px: [f64; 2],
    pub receding_end_px: [f64; 2],
    pub approaching_end_px: [f64; 2],
    /// Projected circle of radius R_e (or half the fitted extent) in the
    /// disk plane.
    pub ellipse_px: Vec<[f64; 2]>,
}

/// Photometric inclination (degrees) from the axis ratio b/a, for an
/// oblate disk with intrinsic axis ratio 0.2.
pub fn inclination_from_axis_ratio(q: f64) -> f64 {
    let q0 = INTRINSIC_AXIS_RATIO;
    let q = q.clamp(q0, 1.0);
    let cos2 = ((q * q - q0 * q0) / (1.0 - q0 * q0)).clamp(0.0, 1.0);
    cos2.sqrt().acos().to_degrees()
}

// Parameter indices.
const E0: usize = 0;
const N0: usize = 1;
const PA: usize = 2;
const INC: usize = 3;
const VSYS: usize = 4;
const VMAX: usize = 5;
const RT: usize = 6;
const NP: usize = 7;

/// Radius in the disk plane (arcsec) of a sky offset (east, north).
fn disk_radius(p: &[f64], east: f64, north: f64) -> f64 {
    let (sp, cp) = p[PA].sin_cos();
    let (de, dn) = (east - p[E0], north - p[N0]);
    let xp = de * sp + dn * cp;
    let yp = -de * cp + dn * sp;
    (xp * xp + (yp / p[INC].cos()).powi(2)).sqrt()
}

/// Model line-of-sight velocity at sky offset (east, north) arcsec.
pub fn disk_velocity(p: &[f64], east: f64, north: f64) -> f64 {
    let (sp, cp) = p[PA].sin_cos();
    let (de, dn) = (east - p[E0], north - p[N0]);
    let xp = de * sp + dn * cp; // along the receding major axis
    let yp = -de * cp + dn * sp; // along the minor axis
    let ci = p[INC].cos();
    let r = (xp * xp + (yp / ci).powi(2)).sqrt();
    if r < 1e-9 {
        return p[VSYS];
    }
    let vrot = p[VMAX] * FRAC_2_PI * (r / p[RT]).atan();
    p[VSYS] + vrot * p[INC].sin() * xp / r
}

struct Point {
    east: f64,
    north: f64,
    v: f64,
    sigma: f64,
    index: usize,
}

/// Measure the velocity map and fit the disk model.
pub fn fit_rotation(cube: &Cube, opts: &RotationOpts) -> Result<RotationResult> {
    let vm = velocity_map(
        cube,
        &VelocityMapOpts {
            z: opts.z,
            snr_min: opts.snr_min,
        },
    )?;
    fit_velocity_map(cube, &vm, opts)
}

/// Fit the disk model to an existing velocity map of `cube`.
pub fn fit_velocity_map(
    cube: &Cube,
    vm: &VelocityMap,
    opts: &RotationOpts,
) -> Result<RotationResult> {
    if vm.nx != cube.nx || vm.ny != cube.ny {
        return Err(Error::Input("velocity map does not match cube".into()));
    }
    let wcs = &cube.wcs;
    let mut points: Vec<Point> = Vec::new();
    for y in 0..vm.ny {
        for x in 0..vm.nx {
            let i = y * vm.nx + x;
            let v = vm.velocity[i];
            if v.is_finite() {
                let [east, north] = wcs.offset_arcsec(x as f64, y as f64);
                let err = vm.velocity_err[i] as f64;
                points.push(Point {
                    east,
                    north,
                    v: v as f64,
                    sigma: (err * err + ERROR_FLOOR_KMS * ERROR_FLOOR_KMS).sqrt(),
                    index: i,
                });
            }
        }
    }
    let mut result = RotationResult {
        status: FitStatus::LowSnr,
        message: String::new(),
        notes: Vec::new(),
        nx: vm.nx,
        ny: vm.ny,
        velocity: vm.velocity.clone(),
        n_valid: vm.n_valid,
        fit: None,
    };
    if points.len() < MIN_SPAXELS {
        result.message = format!(
            "Only {} spaxels have Hα with S/N ≥ {}; at least {MIN_SPAXELS} are needed. \
             The galaxy may have little ionized gas.",
            points.len(),
            opts.snr_min
        );
        return Ok(result);
    }

    // Inclination handling.
    let prior_deg = opts.axis_ratio.map(inclination_from_axis_ratio);
    let (inc_source, inc_start, prior) = match opts.inclination {
        Inclination::Fixed { deg } => ("fixed", deg, None),
        Inclination::Prior { sigma_deg } => match prior_deg {
            Some(d) => (
                "prior",
                d,
                Some((d.to_radians(), sigma_deg.max(0.1).to_radians())),
            ),
            None => ("free", 50.0, None),
        },
        Inclination::Free => ("free", prior_deg.unwrap_or(50.0), None),
    };
    let inc_start = inc_start.clamp(5.0, 85.0);

    let p0 = initial_guess(cube, &points, inc_start.to_radians(), opts);
    let extent = points
        .iter()
        .map(|p| p.east.hypot(p.north))
        .fold(0.0, f64::max)
        .max(1.0);

    let mut cfg = LmConfig::new(NP);
    cfg.lower = vec![
        -extent,
        -extent,
        f64::NEG_INFINITY,
        3f64.to_radians(),
        -500.0,
        -1000.0,
        0.05,
    ];
    cfg.upper = vec![
        extent,
        extent,
        f64::INFINITY,
        87f64.to_radians(),
        500.0,
        1000.0,
        // Beyond the data a turnover radius is meaningless, and leaving it
        // unbounded lets solid-body fits drift forever with V_max ∝ R_t.
        (2.0 * extent).min(60.0),
    ];
    cfg.step = vec![1e-5; NP];
    cfg.max_iterations = 1000;
    // Δχ² below 1e-8 of χ² is far below anything meaningful.
    cfg.tolerance = 1e-8;
    if matches!(opts.inclination, Inclination::Fixed { .. }) {
        cfg.free[INC] = false;
    }

    let run = |pts: &[&Point], start: &[f64]| {
        let n = pts.len();
        let n_res = n + 2 + usize::from(prior.is_some());
        let residuals = |p: &[f64], r: &mut [f64]| {
            for (k, pt) in pts.iter().enumerate() {
                r[k] = (pt.v - disk_velocity(p, pt.east, pt.north)) / pt.sigma;
            }
            // Weak prior tying the kinematic center to the photometric one.
            r[n] = (p[E0] - p0[E0]) / CENTER_PRIOR_ARCSEC;
            r[n + 1] = (p[N0] - p0[N0]) / CENTER_PRIOR_ARCSEC;
            if let Some((mu, s)) = prior {
                r[n + 2] = (p[INC] - mu) / s;
            }
        };
        minimize(residuals, start, n_res, &cfg)
    };

    // Several starting position angles and turnover radii guard against
    // local minima (the velocity-gradient PA can be off for barred or
    // patchy galaxies).
    let all: Vec<&Point> = points.iter().collect();
    let mut best = None;
    let pa_offsets = [0.0, PI / 4.0, -PI / 4.0, PI / 2.0];
    for (dpa, rt) in pa_offsets
        .iter()
        .flat_map(|d| [p0[RT], 1.0, 4.0].map(|r| (*d, r)))
    {
        let mut start = p0.clone();
        start[PA] += dpa;
        start[RT] = rt;
        let fit = run(&all, &start);
        if best
            .as_ref()
            .is_none_or(|b: &crate::fit::LmResult| fit.chi2 < b.chi2)
        {
            best = Some(fit);
        }
    }
    let first = best.expect("at least one start");

    // Clip outliers and refit.
    let resid: Vec<f64> = points
        .iter()
        .map(|pt| pt.v - disk_velocity(&first.params, pt.east, pt.north))
        .collect();
    let rms = (resid.iter().map(|r| r * r).sum::<f64>() / resid.len() as f64).sqrt();
    let kept: Vec<&Point> = points
        .iter()
        .zip(&resid)
        .filter(|(_, r)| r.abs() <= opts.clip_sigma * rms)
        .map(|(p, _)| p)
        .collect();
    let n_clipped = points.len() - kept.len();
    let fit = if n_clipped > 0 && kept.len() >= MIN_SPAXELS {
        run(&kept, &first.params)
    } else {
        first
    };
    let used: Vec<&Point> = if n_clipped > 0 && kept.len() >= MIN_SPAXELS {
        kept
    } else {
        all
    };

    // Normalise so PA points at the receding side.
    let mut p = fit.params.clone();
    if p[VMAX] < 0.0 {
        p[VMAX] = -p[VMAX];
        p[PA] += PI;
    }
    p[PA] = p[PA].rem_euclid(2.0 * PI);

    let n_free = cfg.free.iter().filter(|&&f| f).count();
    let dof = (used.len() as f64 - n_free as f64).max(1.0);
    let chi2_red = fit.chi2 / dof;
    let err = |i: usize| {
        fit.covariance
            .as_ref()
            .map_or(f64::NAN, |c| (c[i * NP + i] * chi2_red.max(1.0)).sqrt())
    };
    let m = |i: usize, v: f64| Measured {
        value: v,
        err: err(i),
    };

    let (sin_pa, cos_pa) = p[PA].sin_cos();
    let (sin_i, cos_i) = p[INC].sin_cos();
    // Minor-axis direction k̂ = (cos PA, −sin PA); normals ±sin i·k̂ + cos i·ẑ.
    let normal_candidates = [
        [sin_i * cos_pa, -sin_i * sin_pa, cos_i],
        [-sin_i * cos_pa, sin_i * sin_pa, cos_i],
    ];
    // The receding side fixes the spin's sky component: L·k̂ < 0.
    let spin_candidates = [
        [-sin_i * cos_pa, sin_i * sin_pa, -cos_i],
        [-sin_i * cos_pa, sin_i * sin_pa, cos_i],
    ];
    let spin_sky_pa_deg = (p[PA].to_degrees() - 90.0).rem_euclid(360.0);

    let cosmo = FlatLcdm::PLANCK18;
    let z = opts.z.max(1e-4);
    let d_a = cosmo.angular_diameter_distance_mpc(z);
    let kpc = cosmo.kpc_per_arcsec(z);
    let rt_kpc = p[RT] * kpc;
    let omega_inner = 2.0 * p[VMAX] / (PI * rt_kpc);
    let at_effective_radius = opts.effective_radius_arcsec.filter(|r| *r > 0.0).map(|re| {
        let re_kpc = re * kpc;
        let v = p[VMAX] * FRAC_2_PI * (re / p[RT]).atan();
        let omega = v / re_kpc;
        AtRadius {
            radius_arcsec: re,
            radius_kpc: re_kpc,
            v_kms: v,
            omega_kms_per_kpc: omega,
            omega_rad_per_s: omega / KM_PER_KPC,
            period_myr: 2.0 * PI * re_kpc * KM_PER_KPC / v / SECONDS_PER_MYR,
        }
    });

    // Maps over the footprint (where the cube has any data).
    let n = vm.nx * vm.ny;
    let mut model = vec![f32::NAN; n];
    let image = cube.image();
    for y in 0..vm.ny {
        for x in 0..vm.nx {
            let i = y * vm.nx + x;
            if image[i].is_finite() || vm.velocity[i].is_finite() {
                let [e, nn] = wcs.offset_arcsec(x as f64, y as f64);
                model[i] = disk_velocity(&p, e, nn) as f32;
            }
        }
    }
    let mut residual = vec![f32::NAN; n];
    let mut ss = 0.0;
    for pt in &used {
        let r = pt.v - model[pt.index] as f64;
        residual[pt.index] = r as f32;
        ss += r * r;
    }
    let residual_rms_kms = (ss / used.len() as f64).sqrt();

    // How far out the data reach in the disk plane, versus the turnover.
    let r_max = used
        .iter()
        .map(|pt| disk_radius(&p, pt.east, pt.north))
        .fold(0.0, f64::max);
    let curve_rising = r_max < 2.0 * p[RT];
    if chi2_red > POOR_FIT_CHI2 && residual_rms_kms > POOR_FIT_RMS_KMS {
        result.notes.push(format!(
            "A rotating disk describes this velocity field poorly (residual RMS {residual_rms_kms:.0} km/s, \
             χ²_red {chi2_red:.1}). The galaxy may be interacting, barred or otherwise disturbed; check \
             the residual map before trusting the numbers."
        ));
    }
    if curve_rising {
        result.notes.push(format!(
            "The rotation curve is still rising at the edge of the data ({:.1}″ in the disk \
             plane, against a turnover radius of {:.1}″), so V_max is an extrapolation. The \
             inner angular speed is the better-constrained quantity.",
            r_max, p[RT]
        ));
    }

    let center_px = wcs.pixel_from_offset(p[E0], p[N0]);
    let ring = opts
        .effective_radius_arcsec
        .filter(|r| *r > 0.0)
        .unwrap_or(extent / 2.0);
    let along = |r: f64| wcs.pixel_from_offset(p[E0] + r * sin_pa, p[N0] + r * cos_pa);
    let overlay = Overlay {
        center_px,
        receding_end_px: along(extent),
        approaching_end_px: along(-extent),
        ellipse_px: (0..=72)
            .map(|k| {
                let t = k as f64 / 72.0 * 2.0 * PI;
                let (xp, yp) = (ring * t.cos(), ring * cos_i * t.sin());
                // Major axis (sin PA, cos PA), minor axis (−cos PA, sin PA).
                let e = p[E0] + xp * sin_pa - yp * cos_pa;
                let nn = p[N0] + xp * cos_pa + yp * sin_pa;
                wcs.pixel_from_offset(e, nn)
            })
            .collect(),
    };

    let inc_deg = p[INC].to_degrees();
    let (status, message) = if !fit.converged {
        (
            FitStatus::NotConverged,
            "The fit did not converge; treat these numbers with caution.".to_string(),
        )
    } else if inc_deg < FACE_ON_DEG {
        (
            FitStatus::TooFaceOn,
            format!(
                "The disk is close to face-on (i ≈ {inc_deg:.0}°), so the position angle and \
                 rotation speed are poorly constrained."
            ),
        )
    } else {
        (
            FitStatus::Ok,
            format!(
                "Fitted {} spaxels ({} clipped as outliers).",
                used.len(),
                n_clipped
            ),
        )
    };
    result.status = status;
    result.message = message;
    result.fit = Some(DiskFit {
        center_px,
        center_offset_arcsec: [m(E0, p[E0]), m(N0, p[N0])],
        center_radec: wcs.radec(center_px[0], center_px[1]),
        pa_deg: Measured {
            value: p[PA].to_degrees(),
            err: err(PA).to_degrees(),
        },
        inclination_deg: Measured {
            value: inc_deg,
            err: if cfg.free[INC] {
                err(INC).to_degrees()
            } else {
                0.0
            },
        },
        inclination_source: inc_source.to_string(),
        inclination_prior_deg: prior_deg,
        vsys_kms: m(VSYS, p[VSYS]),
        vmax_kms: m(VMAX, p[VMAX]),
        turnover_radius_arcsec: m(RT, p[RT]),
        turnover_radius_kpc: rt_kpc,
        normal_candidates,
        spin_candidates,
        spin_sky_pa_deg,
        angular_diameter_distance_mpc: d_a,
        kpc_per_arcsec: kpc,
        omega_inner_kms_per_kpc: omega_inner,
        omega_inner_rad_per_s: omega_inner / KM_PER_KPC,
        at_effective_radius,
        chi2_red,
        residual_rms_kms,
        n_used: used.len(),
        n_clipped,
        converged: fit.converged,
        max_radius_arcsec: r_max,
        curve_still_rising: curve_rising,
        model,
        residual,
        overlay,
    });
    Ok(result)
}

fn initial_guess(cube: &Cube, points: &[Point], inc: f64, opts: &RotationOpts) -> Vec<f64> {
    let [e0, n0] = photometric_center(cube);
    // Weighted plane fit v = a + b·E + c·N; the gradient points to the
    // receding side.
    let ones: Vec<f64> = vec![1.0; points.len()];
    let es: Vec<f64> = points.iter().map(|p| p.east - e0).collect();
    let ns: Vec<f64> = points.iter().map(|p| p.north - n0).collect();
    let vs: Vec<f64> = points.iter().map(|p| p.v).collect();
    let ws: Vec<f64> = points.iter().map(|p| 1.0 / (p.sigma * p.sigma)).collect();
    let pa = crate::fit::linalg::weighted_lstsq(&[&ones, &es, &ns], &vs, &ws)
        .map_or(0.0, |(c, _)| c[1].atan2(c[2]));
    let mut sorted = vs.clone();
    sorted.sort_by(f64::total_cmp);
    let q = |f: f64| sorted[((sorted.len() - 1) as f64 * f).round() as usize];
    let vsys = q(0.5);
    let vmax = ((q(0.9) - q(0.1)) / 2.0 / inc.sin().max(0.2)).max(20.0);
    let rt = opts
        .effective_radius_arcsec
        .filter(|r| *r > 0.0)
        .map_or(2.0, |re| (0.4 * re).clamp(0.5, 10.0));
    vec![e0, n0, pa, inc, vsys, vmax, rt]
}

/// Flux-weighted centroid around the brightest (3×3-smoothed) pixel of the
/// cube's broadband image, as an (East, North) offset in arcsec.
fn photometric_center(cube: &Cube) -> [f64; 2] {
    let (nx, ny) = (cube.nx, cube.ny);
    let img = cube.image();
    let at = |x: isize, y: isize| -> f64 {
        if x < 0 || y < 0 || x >= nx as isize || y >= ny as isize {
            return 0.0;
        }
        let v = img[y as usize * nx + x as usize];
        if v.is_finite() { v as f64 } else { 0.0 }
    };
    let mut peak = (f64::NEG_INFINITY, nx / 2, ny / 2);
    for y in 0..ny as isize {
        for x in 0..nx as isize {
            let s: f64 = (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .map(|(dx, dy)| at(x + dx, y + dy))
                .sum();
            if s > peak.0 {
                peak = (s, x as usize, y as usize);
            }
        }
    }
    let (_, px, py) = peak;
    let (mut sw, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for dy in -2..=2isize {
        for dx in -2..=2isize {
            if dx * dx + dy * dy > 4 {
                continue;
            }
            let (x, y) = (px as isize + dx, py as isize + dy);
            let w = at(x, y).max(0.0);
            sw += w;
            sx += w * x as f64;
            sy += w * y as f64;
        }
    }
    let (cx, cy) = if sw > 0.0 {
        (sx / sw, sy / sw)
    } else {
        (px as f64, py as f64)
    };
    cube.wcs.offset_arcsec(cx, cy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic::SyntheticDisk;

    fn unit(v: [f64; 3]) -> [f64; 3] {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    }

    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    #[test]
    fn photometric_inclination() {
        assert!((inclination_from_axis_ratio(1.0)).abs() < 1e-9);
        assert!((inclination_from_axis_ratio(0.2) - 90.0).abs() < 1e-9);
        // b/a = 0.5 → cos² i = (0.25 − 0.04)/0.96.
        let expect = ((0.21f64 / 0.96).sqrt()).acos().to_degrees();
        assert!((inclination_from_axis_ratio(0.5) - expect).abs() < 1e-9);
    }

    #[test]
    fn model_is_symmetric_and_points_pa_at_receding_side() {
        let p = [
            0.0,
            0.0,
            30f64.to_radians(),
            60f64.to_radians(),
            10.0,
            200.0,
            2.0,
        ];
        let (s, c) = p[PA].sin_cos();
        let rec = disk_velocity(&p, 5.0 * s, 5.0 * c);
        let app = disk_velocity(&p, -5.0 * s, -5.0 * c);
        assert!(rec > 10.0 && app < 10.0);
        assert!(((rec - 10.0) + (app - 10.0)).abs() < 1e-9);
        // Minor axis is at systemic velocity.
        assert!((disk_velocity(&p, -3.0 * c, 3.0 * s) - 10.0).abs() < 1e-9);
    }

    /// The main correctness check: build cubes from a 3D rotating disk with a
    /// known spin vector, then recover the geometry.
    #[test]
    fn recovers_synthetic_disks() {
        let cases = [
            ([0.5, -0.3, 0.8], [16.3, 17.1]),
            ([-0.6, 0.25, -0.55], [17.0, 16.0]),
            ([0.15, 0.9, 0.45], [16.6, 16.9]),
            ([-0.2, -0.4, 0.89], [16.0, 17.4]),
        ];
        for (k, (spin, center)) in cases.into_iter().enumerate() {
            let spin = unit(spin);
            let disk = SyntheticDisk {
                spin,
                center_px: center,
                seed: 100 + k as u64,
                ..SyntheticDisk::default()
            };
            let cube = disk.build();
            let true_inc = spin[2].abs().acos().to_degrees();
            let mut opts = RotationOpts::new(disk.z);
            opts.inclination = Inclination::Free;
            let r = fit_rotation(&cube, &opts).unwrap();
            let f = r
                .fit
                .as_ref()
                .unwrap_or_else(|| panic!("case {k}: {}", r.message));
            assert!(f.converged, "case {k}");
            let [cx, cy] = f.center_px;
            assert!(
                (cx - center[0]).abs() < 0.3 && (cy - center[1]).abs() < 0.3,
                "case {k}: center {cx},{cy} vs {center:?}"
            );
            // Kinematic inclinations are weakly constrained, more so when
            // close to face-on; require agreement within 3σ or 4°.
            let inc = f.inclination_deg;
            assert!(
                (inc.value - true_inc).abs() < (3.0 * inc.err).max(4.0),
                "case {k}: inc {} ± {} vs {true_inc}",
                inc.value,
                inc.err
            );
            assert!(
                (f.vmax_kms.value - disk.vmax).abs() < (3.0 * f.vmax_kms.err).max(0.08 * disk.vmax),
                "case {k}: vmax {} vs {}",
                f.vmax_kms.value,
                disk.vmax
            );
            assert!((f.vsys_kms.value - disk.vsys).abs() < 3.0, "case {k}");
            let best = f
                .spin_candidates
                .iter()
                .map(|c| dot(*c, spin))
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                best > 0.995,
                "case {k}: spin {:?} vs {spin:?}",
                f.spin_candidates
            );
            // Every reported vector is unit length and normals face us.
            for v in f.normal_candidates.iter().chain(&f.spin_candidates) {
                assert!((dot(*v, *v) - 1.0).abs() < 1e-9);
            }
            assert!(f.normal_candidates.iter().all(|n| n[2] > 0.0));
            assert!(
                f.residual_rms_kms < 15.0,
                "case {k}: rms {}",
                f.residual_rms_kms
            );
        }
    }

    #[test]
    fn prior_mode_uses_axis_ratio() {
        let spin = unit([0.4, -0.5, 0.6]);
        let disk = SyntheticDisk {
            spin,
            ..SyntheticDisk::default()
        };
        let cube = disk.build();
        let true_inc = spin[2].acos();
        // Axis ratio that maps back to the true inclination.
        let q0: f64 = 0.2;
        let q = (true_inc.cos().powi(2) * (1.0 - q0 * q0) + q0 * q0).sqrt();
        let mut opts = RotationOpts::new(disk.z);
        opts.axis_ratio = Some(q);
        opts.inclination = Inclination::Prior { sigma_deg: 5.0 };
        opts.effective_radius_arcsec = Some(4.0);
        let r = fit_rotation(&cube, &opts).unwrap();
        let f = r.fit.unwrap();
        assert_eq!(f.inclination_source, "prior");
        assert!((f.inclination_prior_deg.unwrap() - true_inc.to_degrees()).abs() < 1e-6);
        assert!((f.inclination_deg.value - true_inc.to_degrees()).abs() < 3.0);
        let at = f.at_effective_radius.unwrap();
        assert!(at.period_myr > 0.0 && at.omega_kms_per_kpc > 0.0);
        // Period = 2πR/V, so ω·P = 2π in consistent units.
        let omega_per_myr = at.omega_rad_per_s * SECONDS_PER_MYR;
        assert!((omega_per_myr * at.period_myr - 2.0 * PI).abs() < 1e-6);
    }

    #[test]
    fn reports_low_snr_without_gas() {
        let disk = SyntheticDisk {
            ha_peak: 0.0,
            ..SyntheticDisk::default()
        };
        let r = fit_rotation(&disk.build(), &RotationOpts::new(disk.z)).unwrap();
        assert_eq!(r.status, FitStatus::LowSnr);
        assert!(r.fit.is_none());
    }

    #[test]
    fn rejects_redshift_outside_cube() {
        let disk = SyntheticDisk::default();
        assert!(fit_rotation(&disk.build(), &RotationOpts::new(0.5)).is_err());
    }
}
