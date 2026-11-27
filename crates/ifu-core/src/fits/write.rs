//! Minimal FITS writer, used for synthetic test cubes and fixtures.

use super::{BLOCK, CARD, Value};

pub enum ImageData<'a> {
    I16(&'a [i16]),
    I32(&'a [i32]),
    I64(&'a [i64]),
    F32(&'a [f32]),
    F64(&'a [f64]),
}

impl ImageData<'_> {
    fn bitpix(&self) -> i64 {
        match self {
            ImageData::I16(_) => 16,
            ImageData::I32(_) => 32,
            ImageData::I64(_) => 64,
            ImageData::F32(_) => -32,
            ImageData::F64(_) => -64,
        }
    }

    fn len(&self) -> usize {
        match self {
            ImageData::I16(d) => d.len(),
            ImageData::I32(d) => d.len(),
            ImageData::I64(d) => d.len(),
            ImageData::F32(d) => d.len(),
            ImageData::F64(d) => d.len(),
        }
    }

    fn write_be(&self, out: &mut Vec<u8>) {
        match self {
            ImageData::I16(d) => d.iter().for_each(|v| out.extend(v.to_be_bytes())),
            ImageData::I32(d) => d.iter().for_each(|v| out.extend(v.to_be_bytes())),
            ImageData::I64(d) => d.iter().for_each(|v| out.extend(v.to_be_bytes())),
            ImageData::F32(d) => d.iter().for_each(|v| out.extend(v.to_be_bytes())),
            ImageData::F64(d) => d.iter().for_each(|v| out.extend(v.to_be_bytes())),
        }
    }
}

#[derive(Default)]
pub struct FitsWriter {
    out: Vec<u8>,
}

impl FitsWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Write a data-less primary HDU. Must be called first.
    pub fn primary(&mut self, extra: &[(&str, Value)]) {
        assert!(self.out.is_empty(), "primary HDU must come first");
        let mut cards = vec![
            ("SIMPLE", Value::Logical(true)),
            ("BITPIX", Value::Int(8)),
            ("NAXIS", Value::Int(0)),
            ("EXTEND", Value::Logical(true)),
        ];
        cards.extend(extra.iter().cloned());
        self.header(&cards);
    }

    /// Write an IMAGE extension. `axes` is NAXIS1..NAXISn (fastest first).
    pub fn image(&mut self, name: &str, axes: &[usize], data: ImageData, extra: &[(&str, Value)]) {
        assert!(!self.out.is_empty(), "write the primary HDU first");
        assert_eq!(
            axes.iter().product::<usize>(),
            data.len(),
            "axes do not match data"
        );
        let naxis: Vec<String> = (1..=axes.len()).map(|i| format!("NAXIS{i}")).collect();
        let mut cards = vec![
            ("XTENSION", Value::Str("IMAGE".into())),
            ("BITPIX", Value::Int(data.bitpix())),
            ("NAXIS", Value::Int(axes.len() as i64)),
        ];
        for (k, &a) in naxis.iter().zip(axes) {
            cards.push((k.as_str(), Value::Int(a as i64)));
        }
        cards.push(("PCOUNT", Value::Int(0)));
        cards.push(("GCOUNT", Value::Int(1)));
        cards.push(("EXTNAME", Value::Str(name.into())));
        cards.extend(extra.iter().cloned());
        self.header(&cards);
        data.write_be(&mut self.out);
        pad(&mut self.out, 0);
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.out
    }

    fn header(&mut self, cards: &[(&str, Value)]) {
        for (key, value) in cards {
            self.out.extend(format_card(key, value).as_bytes());
        }
        self.out.extend(format!("{:<80}", "END").as_bytes());
        pad(&mut self.out, b' ');
    }
}

fn pad(out: &mut Vec<u8>, byte: u8) {
    let rem = out.len() % BLOCK;
    if rem != 0 {
        out.resize(out.len() + BLOCK - rem, byte);
    }
}

fn format_card(key: &str, value: &Value) -> String {
    let v = match value {
        Value::Logical(b) => format!("{:>20}", if *b { "T" } else { "F" }),
        Value::Int(i) => format!("{i:>20}"),
        Value::Float(f) => format!("{:>20}", format_float(*f)),
        Value::Str(s) => format!("'{:<8}'", s.replace('\'', "''")),
        Value::Undefined => String::new(),
    };
    let mut card = format!("{key:<8}= {v}");
    card.truncate(CARD);
    format!("{card:<80}")
}

fn format_float(f: f64) -> String {
    let s = format!("{f:E}");
    // Ensure it reads back as a float rather than an integer.
    if s.contains('.') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}
