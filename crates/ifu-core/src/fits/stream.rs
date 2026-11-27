use super::{BLOCK, Header};
use crate::{Error, Result};

/// What to do with an HDU's data unit, chosen per HDU from its header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Keep {
    /// Skip the data (header is still recorded).
    Skip,
    /// Decode to `f32`, applying BSCALE/BZERO.
    F32,
    /// Decode to `f64`, applying BSCALE/BZERO.
    F64,
    /// Decode integer data to `i64`, applying BZERO (e.g. unsigned ints).
    I64,
    /// Keep the raw (big-endian) bytes, e.g. for binary tables.
    Raw,
    /// Integer bitmask data reduced to one byte per element: 1 when none of
    /// the given bits are set ("good"), 0 otherwise. Saves memory for large
    /// quality masks.
    GoodIfClear(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum HduData {
    Skipped,
    F32(Vec<f32>),
    F64(Vec<f64>),
    I64(Vec<i64>),
    Raw(Vec<u8>),
    Good(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hdu {
    pub header: Header,
    pub data: HduData,
}

enum State {
    /// Accumulating header blocks.
    Header,
    /// Decoding (or skipping) `remaining` bytes of data, then `pad` bytes of
    /// block padding.
    Data {
        remaining: u64,
        pad: u64,
        decoder: Decoder,
    },
    /// Skipping block padding after a data unit.
    Pad { remaining: u64 },
}

/// Push-based FITS reader. Feed bytes with [`push`](Self::push) in chunks of
/// any size, then call [`finish`](Self::finish).
///
/// `selector(index, header)` decides per HDU whether and how to keep its data.
pub struct StreamReader<S: FnMut(usize, &Header) -> Keep> {
    selector: S,
    state: State,
    buf: Vec<u8>,
    hdus: Vec<Hdu>,
    consumed: u64,
}

impl<S: FnMut(usize, &Header) -> Keep> StreamReader<S> {
    pub fn new(selector: S) -> Self {
        Self {
            selector,
            state: State::Header,
            buf: Vec::with_capacity(BLOCK),
            hdus: Vec::new(),
            consumed: 0,
        }
    }

    /// Total bytes pushed so far.
    pub fn consumed(&self) -> u64 {
        self.consumed
    }

    /// Headers of the HDUs completed or started so far.
    pub fn hdus(&self) -> &[Hdu] {
        &self.hdus
    }

    pub fn push(&mut self, mut bytes: &[u8]) -> Result<()> {
        self.consumed += bytes.len() as u64;
        while !bytes.is_empty() {
            match &mut self.state {
                State::Header => {
                    // Fill one block at a time.
                    let need = BLOCK - self.buf.len() % BLOCK;
                    let take = need.min(bytes.len());
                    self.buf.extend_from_slice(&bytes[..take]);
                    bytes = &bytes[take..];
                    if self.buf.len().is_multiple_of(BLOCK) {
                        self.try_finish_header()?;
                    }
                }
                State::Data {
                    remaining,
                    pad,
                    decoder,
                } => {
                    let take = (*remaining).min(bytes.len() as u64) as usize;
                    decoder.feed(&bytes[..take]);
                    bytes = &bytes[take..];
                    *remaining -= take as u64;
                    if *remaining == 0 {
                        let pad = *pad;
                        let State::Data { decoder, .. } =
                            std::mem::replace(&mut self.state, State::Pad { remaining: pad })
                        else {
                            unreachable!()
                        };
                        let hdu = self.hdus.last_mut().expect("data follows a header");
                        hdu.data = decoder.finish()?;
                    }
                }
                State::Pad { remaining } => {
                    let take = (*remaining).min(bytes.len() as u64) as usize;
                    bytes = &bytes[take..];
                    *remaining -= take as u64;
                    if *remaining == 0 {
                        self.state = State::Header;
                    }
                }
            }
            if let State::Pad { remaining: 0 } = self.state {
                self.state = State::Header;
            }
        }
        Ok(())
    }

    fn try_finish_header(&mut self) -> Result<()> {
        // A block of zero bytes or spaces after the last HDU is tolerated as
        // trailing padding; only parse once a block looks like header text.
        let Some(header) = Header::parse(&self.buf)? else {
            if self.buf.len() > 2_000 * BLOCK {
                return Err(Error::Fits("header has no END card".into()));
            }
            return Ok(());
        };
        self.buf.clear();
        let index = self.hdus.len();
        if index == 0 && header.get_bool("SIMPLE") != Some(true) {
            return Err(Error::Fits("not a FITS file (SIMPLE = T missing)".into()));
        }
        let len = header.data_len()?;
        let keep = if len == 0 {
            Keep::Skip
        } else {
            (self.selector)(index, &header)
        };
        let decoder = Decoder::new(keep, &header, len)?;
        let pad = (BLOCK as u64 - len % BLOCK as u64) % BLOCK as u64;
        self.hdus.push(Hdu {
            header,
            data: HduData::Skipped,
        });
        self.state = if len == 0 {
            State::Header
        } else {
            State::Data {
                remaining: len,
                pad,
                decoder,
            }
        };
        Ok(())
    }

    /// Finish reading. Fails if the stream ended part-way through a data
    /// unit.
    pub fn finish(self) -> Result<Vec<Hdu>> {
        match self.state {
            State::Data { remaining, .. } => Err(Error::Fits(format!(
                "file truncated: {remaining} bytes of data missing"
            ))),
            State::Header if self.buf.iter().any(|&b| b != 0 && b != b' ') => {
                Err(Error::Fits("file truncated inside a header".into()))
            }
            _ => {
                if self.hdus.is_empty() {
                    return Err(Error::Fits("no HDUs found".into()));
                }
                Ok(self.hdus)
            }
        }
    }
}

/// Read a complete in-memory FITS file.
pub fn read_all(bytes: &[u8], selector: impl FnMut(usize, &Header) -> Keep) -> Result<Vec<Hdu>> {
    let mut r = StreamReader::new(selector);
    r.push(bytes)?;
    r.finish()
}

/// Decodes one data unit incrementally, carrying partial elements between
/// chunks.
struct Decoder {
    keep: Keep,
    bitpix: i64,
    width: usize,
    bscale: f64,
    bzero: f64,
    carry: [u8; 8],
    carry_len: usize,
    out: HduData,
}

impl Decoder {
    fn new(keep: Keep, header: &Header, len: u64) -> Result<Self> {
        let bitpix = header.bitpix()?;
        let width = (bitpix.unsigned_abs() / 8) as usize;
        let n = (len / width as u64) as usize;
        let float_data = bitpix < 0;
        if float_data && matches!(keep, Keep::I64 | Keep::GoodIfClear(_)) {
            return Err(Error::Fits(format!(
                "integer decoding requested for float data (BITPIX {bitpix})"
            )));
        }
        let out = match keep {
            Keep::Skip => HduData::Skipped,
            Keep::F32 => HduData::F32(Vec::with_capacity(n)),
            Keep::F64 => HduData::F64(Vec::with_capacity(n)),
            Keep::I64 => HduData::I64(Vec::with_capacity(n)),
            Keep::Raw => HduData::Raw(Vec::with_capacity(len as usize)),
            Keep::GoodIfClear(_) => HduData::Good(Vec::with_capacity(n)),
        };
        Ok(Self {
            keep,
            bitpix,
            width,
            bscale: header.get_f64("BSCALE").unwrap_or(1.0),
            bzero: header.get_f64("BZERO").unwrap_or(0.0),
            carry: [0; 8],
            carry_len: 0,
            out,
        })
    }

    fn feed(&mut self, mut bytes: &[u8]) {
        match self.keep {
            Keep::Skip => return,
            Keep::Raw => {
                if let HduData::Raw(v) = &mut self.out {
                    v.extend_from_slice(bytes);
                }
                return;
            }
            _ => {}
        }
        if self.carry_len > 0 {
            let take = (self.width - self.carry_len).min(bytes.len());
            self.carry[self.carry_len..self.carry_len + take].copy_from_slice(&bytes[..take]);
            self.carry_len += take;
            bytes = &bytes[take..];
            if self.carry_len < self.width {
                return;
            }
            let element = self.carry;
            self.decode(&element[..self.width]);
            self.carry_len = 0;
        }
        let whole = bytes.len() / self.width * self.width;
        self.decode(&bytes[..whole]);
        let rest = &bytes[whole..];
        self.carry[..rest.len()].copy_from_slice(rest);
        self.carry_len = rest.len();
    }

    /// Decode a run of whole elements.
    fn decode(&mut self, bytes: &[u8]) {
        let unscaled = self.bscale == 1.0 && self.bzero == 0.0;
        // Fast path for the overwhelmingly common case: unscaled f32.
        if self.bitpix == -32
            && unscaled
            && let HduData::F32(v) = &mut self.out
        {
            v.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_be_bytes(*c)),
            );
            return;
        }
        let (bscale, bzero) = (self.bscale, self.bzero);
        let bitpix = self.bitpix;
        // Integer offset for the integer outputs. BZERO = 2^63 is the FITS
        // convention for unsigned 64-bit data; `2^63 as i64` would saturate,
        // so use the wrapping equivalent (flipping the sign bit).
        let izero = if bzero == 9_223_372_036_854_775_808.0 {
            i64::MIN
        } else {
            bzero as i64
        };
        let to_f64 = |c: &[u8]| -> f64 {
            match bitpix {
                8 => c[0] as f64,
                16 => i16::from_be_bytes([c[0], c[1]]) as f64,
                32 => i32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f64,
                64 => i64::from_be_bytes(c.try_into().unwrap()) as f64,
                -32 => f32::from_be_bytes([c[0], c[1], c[2], c[3]]) as f64,
                _ => f64::from_be_bytes(c.try_into().unwrap()),
            }
        };
        let to_i64 = |c: &[u8]| -> i64 {
            match bitpix {
                8 => c[0] as i64,
                16 => i16::from_be_bytes([c[0], c[1]]) as i64,
                32 => i32::from_be_bytes([c[0], c[1], c[2], c[3]]) as i64,
                _ => i64::from_be_bytes(c.try_into().unwrap()),
            }
        };
        let elements = bytes.chunks_exact(self.width);
        match (&mut self.out, self.keep) {
            (HduData::F32(v), _) => {
                v.extend(elements.map(|c| (to_f64(c) * bscale + bzero) as f32));
            }
            (HduData::F64(v), _) => v.extend(elements.map(|c| to_f64(c) * bscale + bzero)),
            (HduData::I64(v), _) => {
                v.extend(elements.map(|c| to_i64(c).wrapping_add(izero)));
            }
            (HduData::Good(v), Keep::GoodIfClear(bits)) => {
                v.extend(elements.map(|c| {
                    let value = to_i64(c).wrapping_add(izero) as u64;
                    u8::from(value & bits == 0)
                }));
            }
            _ => {}
        }
    }

    fn finish(self) -> Result<HduData> {
        if self.carry_len != 0 {
            return Err(Error::Fits(
                "data length is not a whole number of elements".into(),
            ));
        }
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fits::write::{FitsWriter, ImageData};

    fn sample_file() -> Vec<u8> {
        let mut w = FitsWriter::new();
        w.primary(&[("OBJECT", crate::fits::Value::Str("test".into()))]);
        let flux: Vec<f32> = (0..2 * 3 * 4).map(|i| i as f32 * 0.5 - 3.0).collect();
        w.image("FLUX", &[2, 3, 4], ImageData::F32(&flux), &[]);
        let mask: Vec<i32> = (0..24)
            .map(|i| if i % 5 == 0 { 1 << 10 } else { i % 3 })
            .collect();
        w.image("MASK", &[2, 3, 4], ImageData::I32(&mask), &[]);
        let wave: Vec<f64> = (0..4).map(|i| 3600.0 + i as f64).collect();
        w.image("WAVE", &[4], ImageData::F64(&wave), &[]);
        w.into_bytes()
    }

    fn selector(_: usize, h: &Header) -> Keep {
        match h.extname() {
            Some("FLUX") => Keep::F32,
            Some("MASK") => Keep::GoodIfClear(1 << 10),
            Some("WAVE") => Keep::F64,
            _ => Keep::Skip,
        }
    }

    fn check(hdus: &[Hdu]) {
        assert_eq!(hdus.len(), 4);
        assert_eq!(hdus[0].header.get_str("OBJECT"), Some("test"));
        let HduData::F32(flux) = &hdus[1].data else {
            panic!("flux not decoded")
        };
        assert_eq!(flux.len(), 24);
        assert_eq!(flux[0], -3.0);
        assert_eq!(flux[23], 8.5);
        let HduData::Good(good) = &hdus[2].data else {
            panic!("mask not decoded")
        };
        assert_eq!(good.iter().filter(|&&g| g == 0).count(), 5);
        assert_eq!(good[0], 0);
        assert_eq!(good[1], 1);
        let HduData::F64(wave) = &hdus[3].data else {
            panic!("wave not decoded")
        };
        assert_eq!(wave, &[3600.0, 3601.0, 3602.0, 3603.0]);
    }

    #[test]
    fn reads_whole_file() {
        check(&read_all(&sample_file(), selector).unwrap());
    }

    #[test]
    fn chunk_boundaries_do_not_matter() {
        let bytes = sample_file();
        for chunk in [1, 3, 7, 80, 2879, 2881, 5000] {
            let mut r = StreamReader::new(selector);
            for c in bytes.chunks(chunk) {
                r.push(c).unwrap();
            }
            check(&r.finish().unwrap());
        }
    }

    #[test]
    fn applies_bscale_bzero() {
        let mut w = FitsWriter::new();
        w.primary(&[]);
        let raw: Vec<i16> = vec![-2, 0, 3];
        w.image(
            "SCALED",
            &[3],
            ImageData::I16(&raw),
            &[
                ("BSCALE", crate::fits::Value::Float(0.5)),
                ("BZERO", crate::fits::Value::Float(10.0)),
            ],
        );
        let hdus = read_all(&w.into_bytes(), |_, _| Keep::F64).unwrap();
        assert_eq!(hdus[1].data, HduData::F64(vec![9.0, 10.0, 11.5]));
    }

    #[test]
    fn unsigned_64_bit_offset() {
        let mut w = FitsWriter::new();
        w.primary(&[]);
        // Stored values are the unsigned values minus 2^63.
        let raw: Vec<i64> = vec![i64::MIN, -1, 0, i64::MAX];
        w.image(
            "U64",
            &[4],
            ImageData::I64(&raw),
            &[("BZERO", crate::fits::Value::Float(9_223_372_036_854_775_808.0))],
        );
        let bytes = w.into_bytes();
        let hdus = read_all(&bytes, |_, _| Keep::I64).unwrap();
        let expected: Vec<u64> = vec![0, (1 << 63) - 1, 1 << 63, u64::MAX];
        assert_eq!(
            hdus[1].data,
            HduData::I64(expected.iter().map(|&u| u as i64).collect())
        );
        // Bit tests see the unsigned value: only 2^63 and u64::MAX have bit 63.
        let hdus = read_all(&bytes, |_, _| Keep::GoodIfClear(1 << 63)).unwrap();
        assert_eq!(hdus[1].data, HduData::Good(vec![1, 1, 0, 0]));
    }

    #[test]
    fn truncated_data_is_an_error() {
        let bytes = sample_file();
        // Inside the last header, and inside the last data unit.
        for cut in [bytes.len() - 2880 - 10, bytes.len() - 2870] {
            assert!(read_all(&bytes[..cut], selector).is_err(), "cut at {cut}");
        }
        // Trailing blank blocks are tolerated.
        let mut padded = bytes.clone();
        padded.extend([0u8; 2880]);
        assert!(read_all(&padded, selector).is_ok());
    }

    #[test]
    fn rejects_non_fits() {
        let junk = vec![b'x'; 2880];
        assert!(read_all(&junk, selector).is_err());
    }
}
