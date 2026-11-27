//! Build the browse catalog from the MaNGA DR17 drpall summary file.

use std::path::PathBuf;

use ifu_core::fits::{Keep, Table, read_all};
use serde::Serialize;

use crate::util::{self, Result};

const DRPALL: &str = "drpall-v3_1_1.fits";
/// DRP3QUAL bit 30: the cube has critical problems and shouldn't be used.
const DRP3QUAL_CRITICAL: i64 = 1 << 30;
/// NSA stellar masses are in M☉ h⁻²; convert with Planck18's h.
const LITTLE_H: f64 = 0.6766;

#[derive(Serialize)]
struct Catalog {
    source: &'static str,
    count: usize,
    entries: Vec<Entry>,
}

/// One cube. Missing catalog values are `null`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    plateifu: String,
    mangaid: String,
    plate: i64,
    ifu: String,
    ra: f64,
    dec: f64,
    z: f64,
    /// Number of fibers in the IFU bundle (19–127).
    ifu_size: i64,
    /// NSA elliptical-Petrosian axis ratio b/a.
    ba: Option<f64>,
    /// NSA elliptical-Petrosian position angle, degrees E of N.
    pa: Option<f64>,
    /// NSA elliptical-Petrosian r-band half-light radius, arcsec.
    re: Option<f64>,
    /// log10 stellar mass (M☉), NSA elliptical Petrosian.
    log_mass: Option<f64>,
    /// DRP3QUAL has non-critical warning bits set.
    warn: bool,
}

pub fn run(args: &[String]) -> Result<()> {
    let drpall = match util::flag(args, "--drpall") {
        Some(p) => PathBuf::from(p),
        None => {
            let dest = util::cache_dir().join(DRPALL);
            util::download(&format!("{}/redux/v3_1_1/{DRPALL}", util::SAS), &dest)?;
            dest
        }
    };
    let out = util::flag(args, "--out").map_or_else(
        || util::repo_root().join("web/public/catalog/manga-dr17.json"),
        PathBuf::from,
    );

    let bytes = std::fs::read(&drpall)?;
    let hdus = read_all(&bytes, |_, h| {
        if h.extname() == Some("MANGA") {
            Keep::Raw
        } else {
            Keep::Skip
        }
    })?;
    let hdu = hdus
        .iter()
        .find(|h| h.header.extname() == Some("MANGA"))
        .ok_or("drpall has no MANGA extension")?;
    let t = Table::from_hdu(hdu)?;
    let col = |name: &str| {
        t.column(name)
            .ok_or_else(|| format!("drpall has no '{name}' column"))
    };
    let (c_plateifu, c_mangaid, c_plate, c_ifu) = (
        col("plateifu")?,
        col("mangaid")?,
        col("plate")?,
        col("ifudsgn")?,
    );
    let (c_ra, c_dec, c_z, c_size) = (
        col("objra")?,
        col("objdec")?,
        col("z")?,
        col("ifudesignsize")?,
    );
    let c_nsa_z = col("nsa_z")?;
    let (c_qual, c_t1, c_t3) = (col("drp3qual")?, col("mngtarg1")?, col("mngtarg3")?);
    let (c_ba, c_phi, c_re, c_mass) = (
        col("nsa_elpetro_ba")?,
        col("nsa_elpetro_phi")?,
        col("nsa_elpetro_th50_r")?,
        col("nsa_elpetro_mass")?,
    );

    let round = |v: f64, digits: i32| {
        let s = 10f64.powi(digits);
        (v * s).round() / s
    };
    // NSA uses −9999 and similar for missing values.
    let valid = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > -999.0);

    let mut entries = Vec::new();
    let mut skipped = (0, 0, 0);
    for r in 0..t.rows() {
        let qual = t.i64(r, c_qual).unwrap_or(0);
        if qual & DRP3QUAL_CRITICAL != 0 {
            skipped.0 += 1;
            continue;
        }
        // Galaxy targets are in the main (mngtarg1) or ancillary (mngtarg3)
        // samples; mngtarg2 alone is stars and sky.
        if t.i64(r, c_t1).unwrap_or(0) == 0 && t.i64(r, c_t3).unwrap_or(0) == 0 {
            skipped.1 += 1;
            continue;
        }
        // Prefer the targeting redshift; fall back to the NSA one.
        let z = valid(t.f64(r, c_z))
            .filter(|z| *z > 0.0)
            .or_else(|| valid(t.f64(r, c_nsa_z)).filter(|z| *z > 0.0));
        let (Some(z), Some(ra), Some(dec)) = (z, valid(t.f64(r, c_ra)), valid(t.f64(r, c_dec)))
        else {
            skipped.2 += 1;
            continue;
        };
        entries.push(Entry {
            plateifu: t.str(r, c_plateifu).unwrap_or_default(),
            mangaid: t.str(r, c_mangaid).unwrap_or_default(),
            plate: t.i64(r, c_plate).unwrap_or(0),
            ifu: t.str(r, c_ifu).unwrap_or_default(),
            ra: round(ra, 6),
            dec: round(dec, 6),
            z: round(z, 6),
            ifu_size: t.i64(r, c_size).unwrap_or(0),
            ba: valid(t.f64(r, c_ba))
                .filter(|v| *v > 0.0)
                .map(|v| round(v, 3)),
            pa: valid(t.f64(r, c_phi)).map(|v| round(v, 1)),
            re: valid(t.f64(r, c_re))
                .filter(|v| *v > 0.0)
                .map(|v| round(v, 2)),
            log_mass: valid(t.f64(r, c_mass))
                .filter(|m| *m > 0.0)
                .map(|m| round(m.log10() - 2.0 * LITTLE_H.log10(), 2)),
            warn: qual != 0,
        });
    }
    entries.sort_by(|a, b| (a.plate, &a.ifu).cmp(&(b.plate, &b.ifu)));
    let catalog = Catalog {
        source: "SDSS DR17 MaNGA drpall-v3_1_1",
        count: entries.len(),
        entries,
    };
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&out, serde_json::to_vec(&catalog)?)?;
    println!(
        "wrote {} galaxies to {} (skipped {} critical, {} non-galaxy, {} without redshift)",
        catalog.count,
        out.display(),
        skipped.0,
        skipped.1,
        skipped.2
    );
    Ok(())
}
