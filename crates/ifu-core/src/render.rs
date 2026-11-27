//! Turning arrays into pixels: colormaps, stretches, limits, and spectrum
//! decimation for drawing.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colormap {
    Viridis,
    Inferno,
    Gray,
    /// Diverging blue (low) → white → red (high); for velocities, blue is
    /// approaching and red is receding.
    Rdbu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stretch {
    Linear,
    Asinh,
    Log,
}

/// How to choose the value range mapped onto the colormap.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Limits {
    /// Clip to the given percentiles (0–100) of finite values.
    Percentile {
        lo: f64,
        hi: f64,
    },
    /// Symmetric about zero, at the given percentile of |value|.
    Symmetric {
        pct: f64,
    },
    Fixed {
        lo: f64,
        hi: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RenderOpts {
    pub colormap: Colormap,
    pub stretch: Stretch,
    pub limits: Limits,
}

/// The output of [`render_rgba`]: RGBA bytes, top row first, plus the
/// value range actually used (for drawing a colorbar).
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub rgba: Vec<u8>,
    pub lo: f64,
    pub hi: f64,
}

// Matplotlib colormaps sampled at 11 evenly spaced points; intermediate
// colors are linearly interpolated, which is visually indistinguishable at
// display size.
const VIRIDIS: [u32; 11] = [
    0x440154, 0x482475, 0x414487, 0x355f8d, 0x2a788e, 0x21918c, 0x22a884, 0x44bf70, 0x7ad151,
    0xbddf26, 0xfde725,
];
const INFERNO: [u32; 11] = [
    0x000004, 0x160b39, 0x420a68, 0x6a176e, 0x932667, 0xbc3754, 0xdd513a, 0xf37819, 0xfca50a,
    0xf6d746, 0xfcffa4,
];
// RdBu reversed so low values are blue.
const RDBU_R: [u32; 11] = [
    0x053061, 0x2166ac, 0x4393c3, 0x92c5de, 0xd1e5f0, 0xf7f7f7, 0xfddbc7, 0xf4a582, 0xd6604d,
    0xb2182b, 0x67001f,
];

/// 256-entry RGB lookup table.
pub fn lut(cmap: Colormap) -> Vec<[u8; 3]> {
    let stops: &[u32] = match cmap {
        Colormap::Viridis => &VIRIDIS,
        Colormap::Inferno => &INFERNO,
        Colormap::Rdbu => &RDBU_R,
        Colormap::Gray => &[0x000000, 0xffffff],
    };
    let channel = |c: u32, shift: u32| ((c >> shift) & 0xff) as f64;
    (0..256)
        .map(|i| {
            let t = i as f64 / 255.0 * (stops.len() - 1) as f64;
            let k = (t.floor() as usize).min(stops.len() - 2);
            let f = t - k as f64;
            let (a, b) = (stops[k], stops[k + 1]);
            let mix = |s| (channel(a, s) * (1.0 - f) + channel(b, s) * f).round() as u8;
            [mix(16), mix(8), mix(0)]
        })
        .collect()
}

/// The `p`-th percentile (0–100) of the finite values, by nearest rank.
pub fn percentile(values: &[f32], p: f64) -> Option<f64> {
    let mut v: Vec<f32> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return None;
    }
    let k = ((p.clamp(0.0, 100.0) / 100.0) * (v.len() - 1) as f64).round() as usize;
    let (_, x, _) = v.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
    Some(*x as f64)
}

/// Resolve [`Limits`] to a concrete `(lo, hi)`; `None` if there are no
/// finite values.
pub fn resolve_limits(values: &[f32], limits: Limits) -> Option<(f64, f64)> {
    let (lo, hi) = match limits {
        Limits::Fixed { lo, hi } => (lo, hi),
        Limits::Percentile { lo, hi } => (percentile(values, lo)?, percentile(values, hi)?),
        Limits::Symmetric { pct } => {
            let abs: Vec<f32> = values.iter().map(|v| v.abs()).collect();
            let m = percentile(&abs, pct)?;
            (-m, m)
        }
    };
    if hi > lo {
        Some((lo, hi))
    } else {
        // Flat image: widen so it still renders.
        Some((lo - 0.5, lo + 0.5))
    }
}

/// Map a normalized value in [0, 1] through a stretch.
pub fn stretch(t: f64, s: Stretch) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match s {
        Stretch::Linear => t,
        Stretch::Asinh => (10.0 * t).asinh() / 10f64.asinh(),
        Stretch::Log => (1.0 + 1000.0 * t).log10() / 1001f64.log10(),
    }
}

/// Render a `[y][x]` image (row 0 = bottom, FITS convention) to RGBA with
/// row 0 at the top, ready for canvas `putImageData`. NaN pixels are fully
/// transparent.
pub fn render_rgba(values: &[f32], nx: usize, ny: usize, opts: &RenderOpts) -> Rendered {
    assert_eq!(values.len(), nx * ny, "image size mismatch");
    let table = lut(opts.colormap);
    let mut rgba = vec![0u8; nx * ny * 4];
    let Some((lo, hi)) = resolve_limits(values, opts.limits) else {
        return Rendered {
            rgba,
            lo: 0.0,
            hi: 1.0,
        };
    };
    let span = hi - lo;
    for y in 0..ny {
        let out_row = ny - 1 - y;
        for x in 0..nx {
            let v = values[y * nx + x];
            if !v.is_finite() {
                continue;
            }
            let t = stretch((v as f64 - lo) / span, opts.stretch);
            let [r, g, b] = table[(t * 255.0).round() as usize];
            let o = (out_row * nx + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Rendered { rgba, lo, hi }
}

/// Decimate `spectrum[start..end]` into `bins` columns for drawing. Returns
/// `[min, max, mean]` per bin (length `3 * bins`); NaN for bins with no
/// finite values. When zoomed in past one channel per bin, each bin shows
/// the channel under it.
pub fn spectrum_envelope(spectrum: &[f32], start: usize, end: usize, bins: usize) -> Vec<f32> {
    let end = end.min(spectrum.len());
    let mut out = vec![f32::NAN; bins * 3];
    if start >= end || bins == 0 {
        return out;
    }
    let n = end - start;
    for b in 0..bins {
        let lo = start + b * n / bins;
        let hi = (start + (b + 1) * n / bins).max(lo + 1).min(end);
        let (mut mn, mut mx, mut sum, mut count) = (f32::INFINITY, f32::NEG_INFINITY, 0f64, 0u32);
        for &v in &spectrum[lo..hi] {
            if v.is_finite() {
                mn = mn.min(v);
                mx = mx.max(v);
                sum += v as f64;
                count += 1;
            }
        }
        if count > 0 {
            out[b * 3] = mn;
            out[b * 3 + 1] = mx;
            out[b * 3 + 2] = (sum / count as f64) as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_endpoints_match_stops() {
        let v = lut(Colormap::Viridis);
        assert_eq!(v.len(), 256);
        assert_eq!(v[0], [0x44, 0x01, 0x54]);
        assert_eq!(v[255], [0xfd, 0xe7, 0x25]);
        let g = lut(Colormap::Gray);
        assert_eq!(g[128], [128, 128, 128]);
        // Diverging map is near-white in the middle.
        let d = lut(Colormap::Rdbu)[128];
        assert!(d.iter().all(|&c| c > 0xe0));
    }

    #[test]
    fn percentiles_ignore_nan() {
        let v = [f32::NAN, 1.0, 2.0, 3.0, 4.0, 5.0, f32::INFINITY];
        assert_eq!(percentile(&v, 0.0), Some(1.0));
        assert_eq!(percentile(&v, 50.0), Some(3.0));
        assert_eq!(percentile(&v, 100.0), Some(5.0));
        assert_eq!(percentile(&[f32::NAN], 50.0), None);
        assert_eq!(
            resolve_limits(&[-3.0, 1.0, 2.0], Limits::Symmetric { pct: 100.0 }),
            Some((-3.0, 3.0))
        );
    }

    #[test]
    fn stretches_are_monotonic_and_bounded() {
        for s in [Stretch::Linear, Stretch::Asinh, Stretch::Log] {
            assert_eq!(stretch(0.0, s), 0.0);
            assert!((stretch(1.0, s) - 1.0).abs() < 1e-12);
            assert!(stretch(0.3, s) < stretch(0.6, s));
            assert_eq!(stretch(2.0, s), stretch(1.0, s));
        }
    }

    #[test]
    fn renders_flipped_with_transparent_nan() {
        // 2×2 image: bottom row [0, 1], top row [NaN, 3].
        let img = [0.0, 1.0, f32::NAN, 3.0];
        let opts = RenderOpts {
            colormap: Colormap::Gray,
            stretch: Stretch::Linear,
            limits: Limits::Fixed { lo: 0.0, hi: 3.0 },
        };
        let r = render_rgba(&img, 2, 2, &opts);
        // Output row 0 is the top row of the image.
        assert_eq!(&r.rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&r.rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&r.rgba[8..12], &[0, 0, 0, 255]);
        assert_eq!(&r.rgba[12..16], &[85, 85, 85, 255]);
        assert_eq!((r.lo, r.hi), (0.0, 3.0));
    }

    #[test]
    fn envelope_decimates_and_zooms() {
        let s: Vec<f32> = (0..10).map(|i| i as f32).collect();
        let e = spectrum_envelope(&s, 0, 10, 2);
        assert_eq!(e, vec![0.0, 4.0, 2.0, 5.0, 9.0, 7.0]);
        // More bins than channels: each bin shows its channel.
        let z = spectrum_envelope(&s, 2, 4, 4);
        assert_eq!(
            z,
            vec![2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0]
        );
        let nan = spectrum_envelope(&[f32::NAN, 1.0], 0, 2, 2);
        assert!(nan[0].is_nan() && nan[3] == 1.0);
    }
}
