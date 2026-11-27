use super::{Hdu, HduData};
use crate::{Error, Result};

/// One binary-table column (FITS standard §7.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    /// TFORM type code: L, X, B, I, J, K, A, E, D, C, M, P, Q.
    pub code: char,
    pub repeat: usize,
    /// Byte offset of the column within a row.
    pub offset: usize,
    /// Total bytes of the column within a row.
    pub width: usize,
}

/// A read-only view over a BINTABLE HDU kept with [`Keep::Raw`](super::Keep::Raw).
pub struct Table<'a> {
    columns: Vec<Column>,
    row_len: usize,
    rows: usize,
    data: &'a [u8],
}

impl<'a> Table<'a> {
    pub fn from_hdu(hdu: &'a Hdu) -> Result<Self> {
        let h = &hdu.header;
        if h.get_str("XTENSION") != Some("BINTABLE") {
            return Err(Error::Fits("HDU is not a BINTABLE".into()));
        }
        let HduData::Raw(data) = &hdu.data else {
            return Err(Error::Fits("BINTABLE data was not kept raw".into()));
        };
        let axes = h.axes()?;
        let (row_len, rows) = match axes.as_slice() {
            [a, b] => (*a, *b),
            _ => return Err(Error::Fits("BINTABLE must have NAXIS = 2".into())),
        };
        let n = h.get_i64("TFIELDS").unwrap_or(0) as usize;
        let mut columns = Vec::with_capacity(n);
        let mut offset = 0;
        for i in 1..=n {
            let form = h
                .get_str(&format!("TFORM{i}"))
                .ok_or_else(|| Error::Fits(format!("missing TFORM{i}")))?;
            let (repeat, code) = parse_tform(form)?;
            let width = column_width(code, repeat)?;
            let name = h
                .get_str(&format!("TTYPE{i}"))
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            columns.push(Column {
                name,
                code,
                repeat,
                offset,
                width,
            });
            offset += width;
        }
        if offset != row_len {
            return Err(Error::Fits(format!(
                "column widths sum to {offset}, but NAXIS1 = {row_len}"
            )));
        }
        if data.len() < row_len * rows {
            return Err(Error::Fits(
                "BINTABLE data shorter than NAXIS1 × NAXIS2".into(),
            ));
        }
        Ok(Self {
            columns,
            row_len,
            rows,
            data,
        })
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Look up a column by case-insensitive name.
    pub fn column(&self, name: &str) -> Option<&Column> {
        let name = name.to_ascii_lowercase();
        self.columns.iter().find(|c| c.name == name)
    }

    fn cell(&self, row: usize, col: &Column) -> &[u8] {
        let start = row * self.row_len + col.offset;
        &self.data[start..start + col.width]
    }

    /// Element `index` of a numeric column, as f64.
    pub fn f64_at(&self, row: usize, col: &Column, index: usize) -> Option<f64> {
        if index >= col.repeat || row >= self.rows {
            return None;
        }
        let c = self.cell(row, col);
        let v = match col.code {
            'B' => c[index] as f64,
            'I' => i16::from_be_bytes(c[index * 2..index * 2 + 2].try_into().ok()?) as f64,
            'J' => i32::from_be_bytes(c[index * 4..index * 4 + 4].try_into().ok()?) as f64,
            'K' => i64::from_be_bytes(c[index * 8..index * 8 + 8].try_into().ok()?) as f64,
            'E' => f32::from_be_bytes(c[index * 4..index * 4 + 4].try_into().ok()?) as f64,
            'D' => f64::from_be_bytes(c[index * 8..index * 8 + 8].try_into().ok()?),
            'L' => match c[index] {
                b'T' => 1.0,
                b'F' => 0.0,
                _ => return None,
            },
            _ => return None,
        };
        Some(v)
    }

    pub fn f64(&self, row: usize, col: &Column) -> Option<f64> {
        self.f64_at(row, col, 0)
    }

    /// Integer value of a B/I/J/K column.
    pub fn i64(&self, row: usize, col: &Column) -> Option<i64> {
        if row >= self.rows {
            return None;
        }
        let c = self.cell(row, col);
        Some(match col.code {
            'B' => c[0] as i64,
            'I' => i16::from_be_bytes(c[..2].try_into().ok()?) as i64,
            'J' => i32::from_be_bytes(c[..4].try_into().ok()?) as i64,
            'K' => i64::from_be_bytes(c[..8].try_into().ok()?),
            _ => return None,
        })
    }

    /// String value of an A column, with trailing NULs and spaces removed.
    pub fn str(&self, row: usize, col: &Column) -> Option<String> {
        if col.code != 'A' || row >= self.rows {
            return None;
        }
        let c = self.cell(row, col);
        let end = c.iter().position(|&b| b == 0).unwrap_or(c.len());
        Some(String::from_utf8_lossy(&c[..end]).trim_end().to_string())
    }
}

fn parse_tform(form: &str) -> Result<(usize, char)> {
    let form = form.trim();
    let digits: String = form.chars().take_while(|c| c.is_ascii_digit()).collect();
    let code = form[digits.len()..]
        .chars()
        .next()
        .ok_or_else(|| Error::Fits(format!("bad TFORM '{form}'")))?;
    let repeat = if digits.is_empty() {
        1
    } else {
        digits
            .parse()
            .map_err(|_| Error::Fits(format!("bad TFORM '{form}'")))?
    };
    Ok((repeat, code))
}

fn column_width(code: char, repeat: usize) -> Result<usize> {
    Ok(match code {
        'L' | 'B' | 'A' => repeat,
        'X' => repeat.div_ceil(8),
        'I' => 2 * repeat,
        'J' | 'E' => 4 * repeat,
        'K' | 'D' | 'C' | 'P' => 8 * repeat,
        'M' | 'Q' => 16 * repeat,
        _ => return Err(Error::Fits(format!("unsupported TFORM code '{code}'"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fits::{Header, Value};

    fn table_hdu() -> Hdu {
        let mut h = Header::new();
        for (k, v) in [
            ("XTENSION", Value::Str("BINTABLE".into())),
            ("BITPIX", Value::Int(8)),
            ("NAXIS", Value::Int(2)),
            ("NAXIS1", Value::Int(6 + 8 + 4 + 8)),
            ("NAXIS2", Value::Int(2)),
            ("TFIELDS", Value::Int(4)),
            ("TTYPE1", Value::Str("PLATEIFU".into())),
            ("TFORM1", Value::Str("6A".into())),
            ("TTYPE2", Value::Str("objra".into())),
            ("TFORM2", Value::Str("D".into())),
            ("TTYPE3", Value::Str("FLAGS".into())),
            ("TFORM3", Value::Str("1J".into())),
            ("TTYPE4", Value::Str("PAIR".into())),
            ("TFORM4", Value::Str("2E".into())),
        ] {
            h.push(k, v);
        }
        let mut data = Vec::new();
        for (name, ra, flag, pair) in [
            ("1-2", 10.5f64, 7i32, [1.5f32, -2.0]),
            ("abcdef", -1.0, -1, [0.0, 3.25]),
        ] {
            let mut s = name.as_bytes().to_vec();
            s.resize(6, 0);
            data.extend(s);
            data.extend(ra.to_be_bytes());
            data.extend(flag.to_be_bytes());
            data.extend(pair[0].to_be_bytes());
            data.extend(pair[1].to_be_bytes());
        }
        Hdu {
            header: h,
            data: HduData::Raw(data),
        }
    }

    #[test]
    fn reads_columns() {
        let hdu = table_hdu();
        let t = Table::from_hdu(&hdu).unwrap();
        assert_eq!(t.rows(), 2);
        let name = t.column("plateifu").unwrap();
        let ra = t.column("OBJRA").unwrap();
        let flags = t.column("flags").unwrap();
        let pair = t.column("pair").unwrap();
        assert_eq!(t.str(0, name).as_deref(), Some("1-2"));
        assert_eq!(t.str(1, name).as_deref(), Some("abcdef"));
        assert_eq!(t.f64(0, ra), Some(10.5));
        assert_eq!(t.i64(1, flags), Some(-1));
        assert_eq!(t.f64_at(0, pair, 1), Some(-2.0));
        assert_eq!(t.f64_at(1, pair, 1), Some(3.25));
        assert_eq!(t.f64_at(1, pair, 2), None);
    }

    #[test]
    fn parses_tforms() {
        assert_eq!(parse_tform("20A").unwrap(), (20, 'A'));
        assert_eq!(parse_tform("D").unwrap(), (1, 'D'));
        assert_eq!(column_width('X', 9).unwrap(), 2);
    }
}
