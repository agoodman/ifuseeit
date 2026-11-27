//! Levenberg–Marquardt non-linear least squares with box bounds and
//! optional fixed parameters. Jacobians are taken by forward differences.

use super::linalg::{cholesky_solve, spd_inverse};

#[derive(Debug, Clone)]
pub struct LmConfig {
    pub max_iterations: usize,
    /// Stop when the relative decrease in χ² falls below this...
    pub tolerance: f64,
    /// ...or when no parameter moves by more than this (relative to
    /// max(|p|, 1)), which ends slow crawls along degenerate valleys.
    pub step_tolerance: f64,
    /// Lower and upper bounds per parameter (use ±∞ for none).
    pub lower: Vec<f64>,
    pub upper: Vec<f64>,
    /// Which parameters are varied; fixed ones keep their initial value.
    pub free: Vec<bool>,
    /// Finite-difference step per parameter.
    pub step: Vec<f64>,
}

impl LmConfig {
    /// Unbounded, all-free configuration for `n` parameters.
    pub fn new(n: usize) -> Self {
        Self {
            max_iterations: 200,
            tolerance: 1e-10,
            step_tolerance: 1e-8,
            lower: vec![f64::NEG_INFINITY; n],
            upper: vec![f64::INFINITY; n],
            free: vec![true; n],
            step: vec![1e-6; n],
        }
    }
}

#[derive(Debug, Clone)]
pub struct LmResult {
    pub params: Vec<f64>,
    /// Sum of squared residuals at the solution.
    pub chi2: f64,
    /// Covariance (`n × n`, row-major) of all parameters at the solution,
    /// from (JᵀJ)⁻¹ over free parameters; rows/columns of fixed parameters
    /// are zero. `None` if singular.
    pub covariance: Option<Vec<f64>>,
    pub iterations: usize,
    pub converged: bool,
}

/// Minimise Σ rᵢ(p)² where `residuals(p, r)` fills `r` (length `n_res`).
pub fn minimize(
    mut residuals: impl FnMut(&[f64], &mut [f64]),
    p0: &[f64],
    n_res: usize,
    cfg: &LmConfig,
) -> LmResult {
    let n = p0.len();
    let free: Vec<usize> = (0..n).filter(|&i| cfg.free[i]).collect();
    let m = free.len();
    let clamp = |p: &mut [f64]| {
        for ((v, lo), hi) in p.iter_mut().zip(&cfg.lower).zip(&cfg.upper) {
            *v = v.clamp(*lo, *hi);
        }
    };
    let mut p = p0.to_vec();
    clamp(&mut p);
    let mut r = vec![0.0; n_res];
    residuals(&p, &mut r);
    let mut chi2 = sum_sq(&r);
    let mut lambda = 1e-3;
    let mut jac = vec![0.0; n_res * m];
    let mut r_trial = vec![0.0; n_res];
    let mut converged = false;
    let mut iterations = 0;

    if m == 0 || !chi2.is_finite() {
        return LmResult {
            params: p,
            chi2,
            covariance: None,
            iterations,
            converged: m == 0,
        };
    }

    let jacobian =
        |p: &[f64], r: &[f64], jac: &mut [f64], res: &mut dyn FnMut(&[f64], &mut [f64])| {
            let mut pp = p.to_vec();
            let mut rr = vec![0.0; n_res];
            for (col, &i) in free.iter().enumerate() {
                let h = cfg.step[i] * p[i].abs().max(1.0);
                // Step away from a bound we sit on.
                let h = if p[i] + h > cfg.upper[i] { -h } else { h };
                pp[i] = p[i] + h;
                res(&pp, &mut rr);
                for k in 0..n_res {
                    jac[k * m + col] = (rr[k] - r[k]) / h;
                }
                pp[i] = p[i];
            }
        };

    let normal = |jac: &[f64], r: &[f64]| {
        let mut jtj = vec![0.0; m * m];
        let mut jtr = vec![0.0; m];
        for k in 0..n_res {
            let row = &jac[k * m..(k + 1) * m];
            for a in 0..m {
                jtr[a] += row[a] * r[k];
                for b in 0..=a {
                    jtj[a * m + b] += row[a] * row[b];
                }
            }
        }
        for a in 0..m {
            for b in 0..a {
                jtj[b * m + a] = jtj[a * m + b];
            }
        }
        (jtj, jtr)
    };

    jacobian(&p, &r, &mut jac, &mut residuals);
    while iterations < cfg.max_iterations {
        iterations += 1;
        let (jtj, jtr) = normal(&jac, &r);
        let mut improved = false;
        // Increase damping until a step lowers χ².
        for _ in 0..30 {
            let mut a = jtj.clone();
            for d in 0..m {
                a[d * m + d] += lambda * jtj[d * m + d].max(1e-12);
            }
            let neg: Vec<f64> = jtr.iter().map(|v| -v).collect();
            let Some(delta) = cholesky_solve(&a, &neg, m) else {
                lambda *= 10.0;
                continue;
            };
            let mut trial = p.clone();
            for (col, &i) in free.iter().enumerate() {
                trial[i] += delta[col];
            }
            clamp(&mut trial);
            residuals(&trial, &mut r_trial);
            let c = sum_sq(&r_trial);
            if c.is_finite() && c <= chi2 {
                let rel = (chi2 - c) / chi2.max(1e-300);
                // Largest step relative to its parameter's magnitude.
                let step = free
                    .iter()
                    .map(|&i| (trial[i] - p[i]).abs() / p[i].abs().max(1.0))
                    .fold(0.0, f64::max);
                p = trial;
                std::mem::swap(&mut r, &mut r_trial);
                chi2 = c;
                lambda = (lambda / 10.0).max(1e-12);
                improved = true;
                if rel < cfg.tolerance || step < cfg.step_tolerance {
                    converged = true;
                }
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            // No downhill step at any damping: we're at a minimum.
            converged = true;
        }
        if converged {
            break;
        }
        jacobian(&p, &r, &mut jac, &mut residuals);
    }

    jacobian(&p, &r, &mut jac, &mut residuals);
    let (jtj, _) = normal(&jac, &r);
    let covariance = spd_inverse(&jtj, m).map(|inv| {
        let mut full = vec![0.0; n * n];
        for (a, &i) in free.iter().enumerate() {
            for (b, &j) in free.iter().enumerate() {
                full[i * n + j] = inv[a * m + b];
            }
        }
        full
    });
    LmResult {
        params: p,
        chi2,
        covariance,
        iterations,
        converged,
    }
}

fn sum_sq(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_exponential_decay() {
        let xs: Vec<f64> = (0..30).map(|i| i as f64 * 0.2).collect();
        let truth = [3.0, 0.7, 0.5];
        let ys: Vec<f64> = xs
            .iter()
            .map(|x| truth[0] * (-truth[1] * x).exp() + truth[2])
            .collect();
        let res = |p: &[f64], r: &mut [f64]| {
            for (i, x) in xs.iter().enumerate() {
                r[i] = p[0] * (-p[1] * x).exp() + p[2] - ys[i];
            }
        };
        let out = minimize(res, &[1.0, 0.1, 0.0], xs.len(), &LmConfig::new(3));
        assert!(out.converged);
        for (a, b) in out.params.iter().zip(truth) {
            assert!((a - b).abs() < 1e-6, "{:?}", out.params);
        }
    }

    #[test]
    fn respects_fixed_and_bounds() {
        let res = |p: &[f64], r: &mut [f64]| {
            r[0] = p[0] - 5.0;
            r[1] = p[1] - 5.0;
        };
        let mut cfg = LmConfig::new(2);
        cfg.free[1] = false;
        cfg.upper[0] = 3.0;
        let out = minimize(res, &[0.0, 1.0], 2, &cfg);
        assert!((out.params[0] - 3.0).abs() < 1e-9);
        assert_eq!(out.params[1], 1.0);
        let cov = out.covariance.unwrap();
        assert_eq!(cov[3], 0.0);
    }
}
