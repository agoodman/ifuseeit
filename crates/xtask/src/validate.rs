//! Compare our Hα kinematics with the MaNGA Data Analysis Pipeline (DAP).
//!
//! For each galaxy we compute our velocity map and disk fit, then fit the
//! same disk model to the DAP's Hα velocity map, and compare the velocities
//! spaxel by spaxel and the kinematic position angles.

use std::fmt::Write as _;
use std::path::PathBuf;

use ifu_core::cube::Cube;
use ifu_core::fits::{HduData, Keep, read_all};
use ifu_core::kinematics::disk_fit::{FitStatus, fit_velocity_map};
use ifu_core::kinematics::{Inclination, RotationOpts, VelocityMap, VelocityMapOpts, velocity_map};
use serde::Deserialize;

use crate::util::{self, Result};

/// DAP maskbit 30: DONOTUSE.
const DAP_DONOTUSE: i64 = 1 << 30;
const DAP_PATH: &str = "analysis/v3_1_1/3.1.0/HYB10-MILESHC-MASTARSSP";
/// Pass thresholds from docs/plans/phase-1.md §8.
const MAX_MEDIAN_DV: f64 = 15.0;
const MAX_DPA: f64 = 10.0;

#[derive(Deserialize)]
struct Catalog {
    entries: Vec<Entry>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Entry {
    plateifu: String,
    z: f64,
    ifu_size: i64,
    ba: Option<f64>,
    re: Option<f64>,
    log_mass: Option<f64>,
}

struct Row {
    entry: Entry,
    n_ours: usize,
    n_dap: usize,
    n_both: usize,
    offset: f64,
    median_dv: f64,
    status: String,
    pa_ours: Option<f64>,
    pa_dap: Option<f64>,
    pa_dap_all: Option<f64>,
    dap_status: FitStatus,
    notes: String,
    inc: Option<f64>,
    vmax: Option<f64>,
    seconds: f64,
}

pub fn run(args: &[String]) -> Result<()> {
    let count: usize = util::flag(args, "--count")
        .map(str::parse)
        .transpose()?
        .unwrap_or(6);
    let report = util::flag(args, "--report").map_or_else(
        || util::repo_root().join("docs/validation/phase-1.md"),
        PathBuf::from,
    );
    let ids: Option<Vec<String>> =
        util::flag(args, "--ids").map(|s| s.split(',').map(str::to_string).collect());

    let catalog_path = util::repo_root().join("web/public/catalog/manga-dr17.json");
    let catalog: Catalog = serde_json::from_slice(
        &std::fs::read(&catalog_path)
            .map_err(|e| format!("{e}: run `cargo xtask catalog` first"))?,
    )?;
    let sample = select(&catalog.entries, count, ids.as_deref());

    let mut rows = Vec::new();
    for entry in sample {
        eprintln!("== {}", entry.plateifu);
        match compare(&entry) {
            Ok(row) => rows.push(row),
            Err(e) => eprintln!("   skipped: {e}"),
        }
    }
    let md = render_report(&rows);
    if let Some(dir) = report.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&report, &md)?;
    println!("{md}\nwrote {}", report.display());
    Ok(())
}

/// A reproducible spread of moderately inclined, mid-mass galaxies (the
/// regime where a rotating gas disk is most likely), using the smaller IFUs
/// to keep downloads modest.
fn select(entries: &[Entry], count: usize, ids: Option<&[String]>) -> Vec<Entry> {
    if let Some(ids) = ids {
        return entries
            .iter()
            .filter(|e| ids.contains(&e.plateifu))
            .cloned()
            .collect();
    }
    let pool: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            matches!(e.ifu_size, 61 | 91)
                && e.z < 0.05
                && e.ba.is_some_and(|q| (0.35..0.7).contains(&q))
                && e.log_mass.is_some_and(|m| (9.6..10.6).contains(&m))
        })
        .collect();
    let stride = (pool.len() / count.max(1)).max(1);
    pool.iter()
        .step_by(stride)
        .take(count)
        .map(|e| (*e).clone())
        .collect()
}

fn compare(entry: &Entry) -> Result<Row> {
    let (plate, ifu) = util::split_plateifu(&entry.plateifu)?;
    let cube_path = util::cached_cube(&entry.plateifu)?;
    let maps_name = format!("manga-{plate}-{ifu}-MAPS-HYB10-MILESHC-MASTARSSP.fits.gz");
    let maps_path = util::cache_dir().join("dap").join(&maps_name);
    util::download(
        &format!("{}/{DAP_PATH}/{plate}/{ifu}/{maps_name}", util::SAS),
        &maps_path,
    )?;

    let start = std::time::Instant::now();
    let cube = util::load_cube(&cube_path)?;
    let ours = velocity_map(
        &cube,
        &VelocityMapOpts {
            z: entry.z,
            snr_min: 3.0,
        },
    )?;
    let opts = RotationOpts {
        z: entry.z,
        snr_min: 3.0,
        inclination: Inclination::Prior { sigma_deg: 5.0 },
        axis_ratio: entry.ba,
        effective_radius_arcsec: entry.re,
        clip_sigma: 3.0,
    };
    let fit_ours = fit_velocity_map(&cube, &ours, &opts)?;
    let seconds = start.elapsed().as_secs_f64();

    let dap = dap_halpha(&cube, &maps_path)?;
    // Fit the DAP map over the same spaxels as ours, so a PA difference
    // reflects the velocity measurements rather than the spaxel selection.
    let mut dap_common = dap.clone();
    dap_common.n_valid = 0;
    for (i, v) in dap_common.velocity.iter_mut().enumerate() {
        if ours.velocity[i].is_finite() && v.is_finite() {
            dap_common.n_valid += 1;
        } else {
            *v = f32::NAN;
        }
    }
    let fit_dap = fit_velocity_map(&cube, &dap_common, &opts)?;
    let fit_dap_all = fit_velocity_map(&cube, &dap, &opts)?;

    let mut diffs = Vec::new();
    for (a, b) in ours.velocity.iter().zip(&dap.velocity) {
        if a.is_finite() && b.is_finite() {
            diffs.push((*a - *b) as f64);
        }
    }
    let offset = median(&mut diffs.clone()).unwrap_or(f64::NAN);
    let mut abs: Vec<f64> = diffs.iter().map(|d| (d - offset).abs()).collect();
    let median_dv = median(&mut abs).unwrap_or(f64::NAN);
    let ok = |s: FitStatus| matches!(s, FitStatus::Ok | FitStatus::TooFaceOn);
    let pa = |r: &ifu_core::kinematics::RotationResult| {
        r.fit
            .as_ref()
            .filter(|_| ok(r.status))
            .map(|f| f.pa_deg.value)
    };
    Ok(Row {
        entry: entry.clone(),
        n_ours: ours.n_valid,
        n_dap: dap.n_valid,
        n_both: diffs.len(),
        offset,
        median_dv,
        status: format!("{:?}", fit_ours.status),
        pa_ours: pa(&fit_ours),
        pa_dap: pa(&fit_dap),
        pa_dap_all: pa(&fit_dap_all),
        dap_status: fit_dap.status,
        notes: {
            let mut n = Vec::new();
            if fit_ours.fit.as_ref().is_some_and(|f| f.curve_still_rising) {
                n.push("rising curve");
            }
            if fit_ours
                .notes
                .iter()
                .any(|t| t.contains("describes this velocity field poorly"))
            {
                n.push("poor disk fit");
            }
            n.join(", ")
        },
        inc: fit_ours.fit.as_ref().map(|f| f.inclination_deg.value),
        vmax: fit_ours.fit.as_ref().map(|f| f.vmax_kms.value),
        seconds,
    })
}

/// The DAP's Hα Gaussian velocity map as a [`VelocityMap`].
fn dap_halpha(cube: &Cube, path: &std::path::Path) -> Result<VelocityMap> {
    let bytes = util::read_maybe_gz(path)?;
    let hdus = read_all(&bytes, |_, h| match h.extname() {
        Some("EMLINE_GVEL" | "EMLINE_GVEL_IVAR") => Keep::F32,
        Some("EMLINE_GVEL_MASK") => Keep::I64,
        _ => Keep::Skip,
    })?;
    let find = |name: &str| {
        hdus.iter()
            .find(|h| h.header.extname() == Some(name))
            .ok_or_else(|| format!("DAP MAPS has no {name}"))
    };
    let vel = find("EMLINE_GVEL")?;
    let channel = (1..=60)
        .find(|i| {
            vel.header
                .get_str(&format!("C{i}"))
                .is_some_and(|s| s.starts_with("Ha-6564"))
        })
        .ok_or("no Ha-6564 channel in EMLINE_GVEL")?
        - 1;
    let (HduData::F32(v), HduData::F32(iv), HduData::I64(m)) = (
        &vel.data,
        &find("EMLINE_GVEL_IVAR")?.data,
        &find("EMLINE_GVEL_MASK")?.data,
    ) else {
        return Err("unexpected DAP data types".into());
    };
    let plane = cube.nx * cube.ny;
    if v.len() < (channel + 1) * plane {
        return Err("DAP map size does not match the cube".into());
    }
    let off = channel * plane;
    let mut out = VelocityMap {
        nx: cube.nx,
        ny: cube.ny,
        velocity: vec![f32::NAN; plane],
        velocity_err: vec![f32::NAN; plane],
        sigma: vec![f32::NAN; plane],
        ha_flux: vec![f32::NAN; plane],
        snr: vec![f32::NAN; plane],
        n_valid: 0,
    };
    for p in 0..plane {
        let (val, ivar, mask) = (v[off + p], iv[off + p], m[off + p]);
        if mask & DAP_DONOTUSE == 0 && ivar > 0.0 && val.is_finite() {
            out.velocity[p] = val;
            out.velocity_err[p] = 1.0 / ivar.sqrt();
            out.n_valid += 1;
        }
    }
    Ok(out)
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

fn pa_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

fn render_report(rows: &[Row]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# Phase 1 validation: Hα kinematics vs. the MaNGA DAP\n\n\
         Generated by `cargo xtask validate`. For each galaxy, our per-spaxel Hα velocities \
         are compared with the DAP `EMLINE_GVEL` Hα map (DR17, `HYB10-MILESHC-MASTARSSP`) \
         where both are valid, after removing the median offset between them. The kinematic \
         position angle is compared by fitting the same disk model (photometric inclination \
         prior, σ = 5°) to both velocity maps over the same spaxels. \"PA DAP (all)\" fits every \
         spaxel the DAP measured, including the low-S/N outskirts our S/N ≥ 3 cut excludes; it \
         shows how much the spaxel selection alone moves the PA.\n\n\
         Targets: median |Δv| ≤ {MAX_MEDIAN_DV} km/s and |ΔPA| ≤ {MAX_DPA}°.\n"
    );
    const COLUMNS: &[&str] = &[
        "Galaxy",
        "IFU",
        "z",
        "Spaxels (ours / DAP / both)",
        "Offset km/s",
        "Median abs Δv km/s",
        "PA ours",
        "PA DAP",
        "abs ΔPA",
        "PA DAP (all)",
        "i",
        "V_max km/s",
        "Fit status",
        "Notes",
        "Time s",
        "Result",
    ];
    let _ = writeln!(s, "| {} |", COLUMNS.join(" | "));
    let _ = writeln!(s, "|{}", "---|".repeat(COLUMNS.len()));
    let mut passed = 0;
    let fmt = |v: Option<f64>, d: usize| v.map_or("–".to_string(), |x| format!("{x:.d$}"));
    for r in rows {
        let dpa = r.pa_ours.zip(r.pa_dap).map(|(a, b)| pa_diff(a, b));
        let dv_ok = r.median_dv.is_finite() && r.median_dv <= MAX_MEDIAN_DV;
        let pa_ok = dpa.is_some_and(|d| d <= MAX_DPA);
        let result = match (r.n_both, dv_ok, pa_ok) {
            (0, ..) => "no overlap",
            (_, true, true) => {
                passed += 1;
                "pass"
            }
            (_, true, false) if dpa.is_none() => "Δv pass; no PA",
            _ => "fail",
        };
        let _ = writeln!(
            s,
            "| {} | {} | {:.4} | {} / {} / {} | {:.1} | {:.1} | {} | {} | {} | {} | {} | {} | {} | {} | {:.1} | {} |",
            r.entry.plateifu,
            r.entry.ifu_size,
            r.entry.z,
            r.n_ours,
            r.n_dap,
            r.n_both,
            r.offset,
            r.median_dv,
            fmt(r.pa_ours, 1),
            r.pa_dap
                .map_or_else(|| format!("– ({:?})", r.dap_status), |v| format!("{v:.1}")),
            fmt(dpa, 1),
            fmt(r.pa_dap_all, 1),
            fmt(r.inc, 1),
            fmt(r.vmax, 0),
            r.status,
            if r.notes.is_empty() { "–" } else { &r.notes },
            r.seconds,
            result
        );
    }
    let _ = writeln!(
        s,
        "\n{passed} of {} galaxies pass both targets.",
        rows.len()
    );
    s
}
