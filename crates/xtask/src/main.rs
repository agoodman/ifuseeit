//! Developer tasks for IFU See It. Run with `cargo xtask <command>`.

mod catalog;
mod util;
mod validate;

use std::path::PathBuf;
use std::process::ExitCode;

use ifu_core::render::{Colormap, Limits, RenderOpts, Stretch, render_rgba};
use ifu_core::synthetic::SyntheticDisk;

const USAGE: &str = "\
usage: cargo xtask <command> [options]

commands:
  catalog [--drpall PATH] [--out PATH]
      Download the MaNGA DR17 drpall file (cached in .cache/) and write the
      browse catalog to web/public/catalog/manga-dr17.json.
  fetch <plate-ifu>
      Download a LOGCUBE into .cache/cubes/.
  inspect <cube.fits[.gz] | plate-ifu> [--png PATH] [--channel N | --image | --velocity Z]
      Print a cube's dimensions and wavelength range; optionally write a PNG
      of a channel (default: the middle one), the broadband image, or the Hα
      velocity map at redshift Z.
  synth --out PATH [--plateifu ID] [--size N]
      Write a synthetic rotating-disk LOGCUBE (.fits.gz) for tests.
  validate [--count N] [--ids A,B,...] [--report PATH]
      Compare our Hα velocity maps and kinematic PAs with the MaNGA DAP on
      real galaxies, and write a markdown report.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("catalog") => catalog::run(&args[1..]),
        Some("fetch") => fetch(&args[1..]),
        Some("inspect") => inspect(&args[1..]),
        Some("synth") => synth(&args[1..]),
        Some("validate") => validate::run(&args[1..]),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn fetch(args: &[String]) -> util::Result<()> {
    let id = args
        .first()
        .ok_or("fetch needs a plate-ifu, e.g. 8485-1901")?;
    let path = util::cached_cube(id)?;
    println!("{}", path.display());
    Ok(())
}

fn inspect(args: &[String]) -> util::Result<()> {
    let target = args.first().ok_or("inspect needs a file or plate-ifu")?;
    let path = if std::path::Path::new(target).exists() {
        PathBuf::from(target)
    } else {
        util::cached_cube(target)?
    };
    let start = std::time::Instant::now();
    let cube = util::load_cube(&path)?;
    let elapsed = start.elapsed();
    let wave = cube.wavelengths();
    println!("file        {}", path.display());
    println!("plateifu    {}", cube.meta.plateifu);
    println!("mangaid     {}", cube.meta.mangaid);
    println!(
        "dimensions  {} × {} spaxels × {} channels",
        cube.nx, cube.ny, cube.nchan
    );
    println!("wavelength  {:.1}–{:.1} Å", wave[0], wave[wave.len() - 1]);
    println!("pixel scale {:.3}″", cube.wcs.pixel_scale_arcsec());
    println!("flux unit   {}", cube.meta.flux_unit);
    println!("loaded in   {:.2} s", elapsed.as_secs_f64());
    if let Some(png) = util::flag(args, "--png") {
        let path = PathBuf::from(png);
        if args.iter().any(|a| a == "--image") {
            write_png(cube.image(), cube.nx, cube.ny, false, &path)?;
            println!("wrote the broadband image to {png}");
        } else if let Some(z) = util::flag(args, "--velocity") {
            let vm = ifu_core::kinematics::velocity_map(
                &cube,
                &ifu_core::kinematics::VelocityMapOpts {
                    z: z.parse()?,
                    snr_min: 3.0,
                },
            )?;
            write_png(&vm.velocity, cube.nx, cube.ny, true, &path)?;
            println!(
                "wrote the Hα velocity map ({} spaxels) to {png}",
                vm.n_valid
            );
        } else {
            let ch = util::flag(args, "--channel")
                .map(|c| c.parse::<usize>())
                .transpose()?
                .unwrap_or(cube.nchan / 2)
                .min(cube.nchan - 1);
            write_png(&cube.slice(ch, 0), cube.nx, cube.ny, false, &path)?;
            println!("wrote channel {ch} ({:.1} Å) to {png}", wave[ch]);
        }
    }
    Ok(())
}

fn write_png(
    values: &[f32],
    nx: usize,
    ny: usize,
    diverging: bool,
    path: &PathBuf,
) -> util::Result<()> {
    let opts = if diverging {
        RenderOpts {
            colormap: Colormap::Rdbu,
            stretch: Stretch::Linear,
            limits: Limits::Symmetric { pct: 99.0 },
        }
    } else {
        RenderOpts {
            colormap: Colormap::Inferno,
            stretch: Stretch::Asinh,
            limits: Limits::Percentile { lo: 1.0, hi: 99.5 },
        }
    };
    let img = render_rgba(values, nx, ny, &opts);
    // Upscale so the PNG is viewable.
    let scale = (512 / nx.max(ny)).max(1);
    let (w, h) = (nx * scale, ny * scale);
    let mut big = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let s = ((y / scale) * nx + x / scale) * 4;
            let d = (y * w + x) * 4;
            big[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
        }
    }
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&big)?;
    Ok(())
}

fn synth(args: &[String]) -> util::Result<()> {
    let out = util::flag(args, "--out").ok_or("synth needs --out PATH")?;
    let plateifu = util::flag(args, "--plateifu").unwrap_or("99999-1901");
    let size = util::flag(args, "--size")
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(34);
    // 6300–6900 Å at MaNGA's 1e-4 dex step: small, but Hα and [N II] are
    // sampled exactly as in real data.
    let disk = SyntheticDisk {
        nx: size,
        ny: size,
        center_px: [size as f64 / 2.0 - 0.8, size as f64 / 2.0 - 0.1],
        ..SyntheticDisk::default()
    };
    let fits = disk.to_logcube_fits(plateifu);
    let path = PathBuf::from(out);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    util::write_gz(&path, &fits)?;
    println!(
        "wrote {} ({}×{}×{}, {} bytes uncompressed)",
        path.display(),
        size,
        size,
        disk.nchan,
        fits.len()
    );
    Ok(())
}
