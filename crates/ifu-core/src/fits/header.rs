use crate::{Error, Result};

/// A parsed header value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Logical(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// Keyword present with an empty value.
    Undefined,
}

/// An ordered list of header keywords and their values. Commentary cards
/// (COMMENT, HISTORY, blank) are dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    cards: Vec<(String, Value)>,
}

impl Header {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse header cards from complete 2880-byte blocks. Returns `Ok(None)`
    /// if no END card has been seen yet (more blocks needed).
    pub fn parse(bytes: &[u8]) -> Result<Option<Header>> {
        debug_assert!(bytes.len().is_multiple_of(super::CARD));
        let mut header = Header::new();
        // A string ending in '&' may be continued by following CONTINUE cards.
        let mut continuing: Option<usize> = None;
        for raw in bytes.as_chunks::<{ super::CARD }>().0 {
            let card = String::from_utf8_lossy(raw);
            let key = card.get(..8).unwrap_or("").trim_end();
            if key == "END" {
                return Ok(Some(header));
            }
            if key == "CONTINUE" {
                if let Some(idx) = continuing {
                    let more = parse_string(card.get(8..).unwrap_or("").trim_start())?;
                    if let Value::Str(s) = &mut header.cards[idx].1 {
                        s.pop(); // trailing '&'
                        s.push_str(&more);
                        if !s.ends_with('&') {
                            continuing = None;
                        }
                    }
                }
                continue;
            }
            continuing = None;
            if key.is_empty() || card.get(8..10) != Some("= ") {
                continue; // commentary card
            }
            let value = parse_value(card.get(10..).unwrap_or(""))?;
            if let Value::Str(s) = &value
                && s.ends_with('&')
            {
                continuing = Some(header.cards.len());
            }
            header.cards.push((key.to_string(), value));
        }
        Ok(None)
    }

    pub fn push(&mut self, key: &str, value: Value) {
        self.cards.push((key.to_string(), value));
    }

    /// Set a keyword, replacing an existing value.
    pub fn set(&mut self, key: &str, value: Value) {
        match self.cards.iter_mut().find(|(k, _)| k == key) {
            Some(card) => card.1 = value,
            None => self.push(key, value),
        }
    }

    pub fn cards(&self) -> &[(String, Value)] {
        &self.cards
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.cards.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        match self.get(key)? {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Value::Int(i) => Some(*i),
            Value::Float(f) if f.fract() == 0.0 => Some(*f as i64),
            _ => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Logical(b) => Some(*b),
            _ => None,
        }
    }

    pub fn extname(&self) -> Option<&str> {
        self.get_str("EXTNAME")
    }

    pub fn bitpix(&self) -> Result<i64> {
        let b = self
            .get_i64("BITPIX")
            .ok_or_else(|| Error::Fits("missing BITPIX".into()))?;
        match b {
            8 | 16 | 32 | 64 | -32 | -64 => Ok(b),
            _ => Err(Error::Fits(format!("unsupported BITPIX {b}"))),
        }
    }

    /// Axis lengths NAXIS1..NAXISn.
    pub fn axes(&self) -> Result<Vec<usize>> {
        let n = self
            .get_i64("NAXIS")
            .ok_or_else(|| Error::Fits("missing NAXIS".into()))?;
        (1..=n)
            .map(|i| {
                self.get_i64(&format!("NAXIS{i}"))
                    .filter(|v| *v >= 0)
                    .map(|v| v as usize)
                    .ok_or_else(|| Error::Fits(format!("missing or invalid NAXIS{i}")))
            })
            .collect()
    }

    /// Size of the data unit in bytes, excluding the padding to a block
    /// boundary (FITS standard §4.4.1).
    pub fn data_len(&self) -> Result<u64> {
        let axes = self.axes()?;
        if axes.is_empty() {
            return Ok(0);
        }
        let bits = self.bitpix()?.unsigned_abs();
        // Random-groups files have NAXIS1 = 0 and are not supported; they
        // simply come out as zero-length here.
        let elements: u64 = axes.iter().map(|&a| a as u64).product();
        let pcount = self.get_i64("PCOUNT").unwrap_or(0).max(0) as u64;
        let gcount = self.get_i64("GCOUNT").unwrap_or(1).max(1) as u64;
        Ok(bits / 8 * gcount * (pcount + elements))
    }
}

fn parse_value(field: &str) -> Result<Value> {
    let s = field.trim_start();
    if s.starts_with('\'') {
        return Ok(Value::Str(parse_string(s)?));
    }
    // Everything before an inline comment.
    let token = s.split('/').next().unwrap_or("").trim();
    if token.is_empty() {
        return Ok(Value::Undefined);
    }
    match token {
        "T" => return Ok(Value::Logical(true)),
        "F" => return Ok(Value::Logical(false)),
        _ => {}
    }
    if let Ok(i) = token.parse::<i64>() {
        return Ok(Value::Int(i));
    }
    let normalized = token.replace(['D', 'd'], "E");
    if let Ok(f) = normalized.parse::<f64>() {
        return Ok(Value::Float(f));
    }
    // Complex values "(re, im)" and anything else we don't need.
    Ok(Value::Undefined)
}

/// Parse a quoted FITS string starting at `s[0] == '\''`. Doubled quotes are
/// an escaped quote; trailing spaces are not significant.
fn parse_string(s: &str) -> Result<String> {
    let mut chars = s.chars();
    if chars.next() != Some('\'') {
        return Ok(String::new());
    }
    let mut out = String::new();
    let mut it = chars.peekable();
    loop {
        match it.next() {
            Some('\'') => {
                if it.peek() == Some(&'\'') {
                    it.next();
                    out.push('\'');
                } else {
                    break;
                }
            }
            Some(c) => out.push(c),
            None => return Err(Error::Fits("unterminated string in header".into())),
        }
    }
    Ok(out.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(s: &str) -> String {
        format!("{s:<80}")
    }

    fn blocks(cards: &[&str]) -> Vec<u8> {
        let mut s: String = cards.iter().map(|c| card(c)).collect();
        s.push_str(&card("END"));
        while !s.len().is_multiple_of(2880) {
            s.push(' ');
        }
        s.into_bytes()
    }

    #[test]
    fn parses_value_types() {
        let h = Header::parse(&blocks(&[
            "SIMPLE  =                    T / conforms",
            "BITPIX  =                  -32",
            "NAXIS   =                    0",
            "CRVAL1  =    1.2345678901234D2 / Fortran exponent",
            "CD1_1   = -0.000138888888888889",
            "EXTNAME = 'FLUX    '           / name",
            "QUOTE   = 'it''s'",
            "EMPTY   =",
            "COMMENT this is ignored",
            "HISTORY so is this",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(h.get_bool("SIMPLE"), Some(true));
        assert_eq!(h.bitpix().unwrap(), -32);
        assert_eq!(h.get_f64("CRVAL1"), Some(123.45678901234));
        assert!((h.get_f64("CD1_1").unwrap() + 0.000138888888888889).abs() < 1e-18);
        assert_eq!(h.extname(), Some("FLUX"));
        assert_eq!(h.get_str("QUOTE"), Some("it's"));
        assert_eq!(h.get("EMPTY"), Some(&Value::Undefined));
        assert_eq!(h.cards().len(), 8);
    }

    #[test]
    fn joins_continue_cards() {
        let h = Header::parse(&blocks(&[
            "LONG    = 'first part &'",
            "CONTINUE  'second part&'",
            "CONTINUE  ' end'",
            "NEXT    = 1",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(h.get_str("LONG"), Some("first part second part end"));
        assert_eq!(h.get_i64("NEXT"), Some(1));
    }

    #[test]
    fn needs_more_without_end() {
        let mut s = card("SIMPLE  = T");
        while s.len() < 2880 {
            s.push(' ');
        }
        assert_eq!(Header::parse(s.as_bytes()).unwrap(), None);
    }

    #[test]
    fn data_len_includes_pcount_gcount() {
        let h = Header::parse(&blocks(&[
            "XTENSION= 'BINTABLE'",
            "BITPIX  = 8",
            "NAXIS   = 2",
            "NAXIS1  = 24",
            "NAXIS2  = 10",
            "PCOUNT  = 16",
            "GCOUNT  = 1",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(h.data_len().unwrap(), 256);
        assert_eq!(h.axes().unwrap(), vec![24, 10]);
    }
}
