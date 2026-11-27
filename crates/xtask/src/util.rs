use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use ifu_core::cube::Cube;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const SAS: &str = "https://data.sdss.org/sas/dr17/manga/spectro";

/// Repository root (two levels above this crate).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crate lives in crates/xtask")
        .to_path_buf()
}

pub fn cache_dir() -> PathBuf {
    repo_root().join(".cache")
}

/// Value following `name` in `args`.
pub fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// Download `url` to `dest` unless it already exists. Uses curl, writing to
/// a temporary file first so interrupted downloads aren't mistaken for
/// complete ones.
pub fn download(url: &str, dest: &Path) -> Result<()> {
    if dest.exists() {
        return Ok(());
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = dest.with_extension("part");
    eprintln!("downloading {url}");
    let status = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(&part)
        .arg(url)
        .status()?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(format!("download failed ({status}): {url}").into());
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}

pub fn split_plateifu(id: &str) -> Result<(&str, &str)> {
    let (plate, ifu) = id
        .split_once('-')
        .ok_or_else(|| format!("'{id}' is not a plate-ifu like 8485-1901"))?;
    if plate.is_empty()
        || ifu.is_empty()
        || !(plate.chars().chain(ifu.chars()).all(|c| c.is_ascii_digit()))
    {
        return Err(format!("'{id}' is not a plate-ifu like 8485-1901").into());
    }
    Ok((plate, ifu))
}

pub fn cube_url(id: &str) -> Result<String> {
    let (plate, ifu) = split_plateifu(id)?;
    Ok(format!(
        "{SAS}/redux/v3_1_1/{plate}/stack/manga-{plate}-{ifu}-LOGCUBE.fits.gz"
    ))
}

/// Path of a cached LOGCUBE, downloading it if needed.
pub fn cached_cube(id: &str) -> Result<PathBuf> {
    let url = cube_url(id)?;
    let dest = cache_dir()
        .join("cubes")
        .join(format!("manga-{id}-LOGCUBE.fits.gz"));
    download(&url, &dest)?;
    Ok(dest)
}

/// Read a file, gunzipping if it ends in `.gz`.
pub fn read_maybe_gz(path: &Path) -> Result<Vec<u8>> {
    let raw = std::fs::read(path)?;
    if path.extension().is_some_and(|e| e == "gz") {
        let mut out = Vec::with_capacity(raw.len() * 3);
        flate2::read::MultiGzDecoder::new(&raw[..]).read_to_end(&mut out)?;
        Ok(out)
    } else {
        Ok(raw)
    }
}

/// Stream-load a LOGCUBE (optionally gzipped) without holding the whole
/// uncompressed file in memory, like the browser does.
pub fn load_cube(path: &Path) -> Result<Cube> {
    let file = std::fs::File::open(path)?;
    let mut reader: Box<dyn Read> = if path.extension().is_some_and(|e| e == "gz") {
        Box::new(flate2::read::MultiGzDecoder::new(std::io::BufReader::new(
            file,
        )))
    } else {
        Box::new(std::io::BufReader::new(file))
    };
    let mut stream = Cube::logcube_reader();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        stream.push(&buf[..n])?;
    }
    Ok(Cube::from_logcube_hdus(stream.finish()?)?)
}

pub fn write_gz(path: &Path, bytes: &[u8]) -> Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    enc.write_all(bytes)?;
    enc.finish()?;
    Ok(())
}
