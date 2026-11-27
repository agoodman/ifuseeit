//! Tiny dense linear algebra for the small systems our fits produce.

/// Solve `A x = b` for symmetric positive-definite `A` (row-major `n × n`)
/// by Cholesky decomposition. Returns `None` if `A` is not positive definite.
pub fn cholesky_solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let l = cholesky(a, n)?;
    // Forward then back substitution.
    let mut y = vec![0.0; n];
    for i in 0..n {
        let s: f64 = (0..i).map(|k| l[i * n + k] * y[k]).sum();
        y[i] = (b[i] - s) / l[i * n + i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| l[k * n + i] * x[k]).sum();
        x[i] = (y[i] - s) / l[i * n + i];
    }
    Some(x)
}

/// Inverse of a symmetric positive-definite matrix.
pub fn spd_inverse(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut inv = vec![0.0; n * n];
    for j in 0..n {
        let mut e = vec![0.0; n];
        e[j] = 1.0;
        let col = cholesky_solve(a, &e, n)?;
        for i in 0..n {
            inv[i * n + j] = col[i];
        }
    }
    Some(inv)
}

fn cholesky(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = (0..j).map(|k| l[i * n + k] * l[j * n + k]).sum();
            if i == j {
                let d = a[i * n + i] - s;
                if d <= 0.0 || !d.is_finite() {
                    return None;
                }
                l[i * n + i] = d.sqrt();
            } else {
                l[i * n + j] = (a[i * n + j] - s) / l[j * n + j];
            }
        }
    }
    Some(l)
}

/// Weighted linear least squares: minimise Σ wᵢ (yᵢ − Σⱼ cⱼ fⱼ(xᵢ))².
/// `basis` holds each basis function evaluated at every point
/// (`basis[j][i]`). Returns the coefficients and their covariance.
pub fn weighted_lstsq(basis: &[&[f64]], y: &[f64], w: &[f64]) -> Option<(Vec<f64>, Vec<f64>)> {
    let m = basis.len();
    let mut ata = vec![0.0; m * m];
    let mut atb = vec![0.0; m];
    for i in 0..y.len() {
        for j in 0..m {
            let fj = basis[j][i] * w[i];
            atb[j] += fj * y[i];
            for k in 0..=j {
                ata[j * m + k] += fj * basis[k][i];
            }
        }
    }
    for j in 0..m {
        for k in 0..j {
            ata[k * m + j] = ata[j * m + k];
        }
    }
    let coef = cholesky_solve(&ata, &atb, m)?;
    let cov = spd_inverse(&ata, m)?;
    Some((coef, cov))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_spd_system() {
        let a = [4.0, 2.0, 2.0, 3.0];
        let x = cholesky_solve(&a, &[2.0, 1.0], 2).unwrap();
        assert!((x[0] - 0.5).abs() < 1e-12 && x[1].abs() < 1e-12);
        let inv = spd_inverse(&a, 2).unwrap();
        assert!((inv[0] - 0.375).abs() < 1e-12 && (inv[1] + 0.25).abs() < 1e-12);
        assert!(cholesky_solve(&[1.0, 2.0, 2.0, 1.0], &[1.0, 1.0], 2).is_none());
    }

    #[test]
    fn fits_a_line() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y: Vec<f64> = x.iter().map(|v| 1.0 + 2.0 * v).collect();
        let ones = [1.0; 4];
        let (c, _) = weighted_lstsq(&[&ones, &x], &y, &[1.0; 4]).unwrap();
        assert!((c[0] - 1.0).abs() < 1e-12 && (c[1] - 2.0).abs() < 1e-12);
    }
}
