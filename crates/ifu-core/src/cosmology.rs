//! Distances in a flat ΛCDM cosmology, for converting angles to kpc.

/// Speed of light in km/s.
pub const C_KMS: f64 = 299_792.458;
/// Kilometres in a kiloparsec.
pub const KM_PER_KPC: f64 = 3.085_677_581e16;
/// Seconds in a megayear (Julian years).
pub const SECONDS_PER_MYR: f64 = 3.155_76e13;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatLcdm {
    /// Hubble constant in km/s/Mpc.
    pub h0: f64,
    /// Matter density parameter; Ω_Λ = 1 − Ω_m (radiation neglected).
    pub omega_m: f64,
}

impl FlatLcdm {
    /// Planck 2018 (TT,TE,EE+lowE+lensing+BAO) parameters.
    pub const PLANCK18: FlatLcdm = FlatLcdm {
        h0: 67.66,
        omega_m: 0.3097,
    };

    fn inv_e(&self, z: f64) -> f64 {
        let zp = 1.0 + z;
        1.0 / (self.omega_m * zp * zp * zp + (1.0 - self.omega_m)).sqrt()
    }

    /// Line-of-sight comoving distance in Mpc (Simpson's rule).
    pub fn comoving_distance_mpc(&self, z: f64) -> f64 {
        if z <= 0.0 {
            return 0.0;
        }
        let n = 1000; // even
        let h = z / n as f64;
        let mut s = self.inv_e(0.0) + self.inv_e(z);
        for i in 1..n {
            let w = if i % 2 == 1 { 4.0 } else { 2.0 };
            s += w * self.inv_e(i as f64 * h);
        }
        C_KMS / self.h0 * s * h / 3.0
    }

    pub fn angular_diameter_distance_mpc(&self, z: f64) -> f64 {
        self.comoving_distance_mpc(z) / (1.0 + z)
    }

    /// Proper transverse size of one arcsecond at redshift `z`, in kpc.
    pub fn kpc_per_arcsec(&self, z: f64) -> f64 {
        self.angular_diameter_distance_mpc(z) * 1000.0 * std::f64::consts::PI / (180.0 * 3600.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_einstein_de_sitter_analytic() {
        // Ω_m = 1: D_C = 2c/H0 · (1 − 1/√(1+z)).
        let eds = FlatLcdm {
            h0: 70.0,
            omega_m: 1.0,
        };
        for z in [0.01, 0.1, 1.0, 3.0] {
            let exact = 2.0 * C_KMS / 70.0 * (1.0 - 1.0 / (1.0f64 + z).sqrt());
            let got = eds.comoving_distance_mpc(z);
            assert!((got / exact - 1.0).abs() < 1e-9, "z={z}: {got} vs {exact}");
        }
    }

    #[test]
    fn low_redshift_series() {
        // D_C ≈ (c/H0) (z − ¾ Ω_m z²) for small z.
        let c = FlatLcdm::PLANCK18;
        let z = 0.01;
        let approx = C_KMS / c.h0 * (z - 0.75 * c.omega_m * z * z);
        assert!((c.comoving_distance_mpc(z) / approx - 1.0).abs() < 1e-4);
        // A typical MaNGA redshift: about 0.6 kpc per arcsec.
        let s = c.kpc_per_arcsec(0.03);
        assert!((0.60..0.64).contains(&s), "{s}");
    }
}
