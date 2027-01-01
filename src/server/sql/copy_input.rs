use super::{SqlError, engine};

pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 10000;
type Rows = Vec<Vec<Option<String>>>;

pub struct CopyInput {
    pub(super) plan: engine::PreparedInsert,
    pub path: Option<String>,
    pub(super) temporary: bool,
    csv: bool,
    encoding: String,
    data: Vec<u8>,
}

impl CopyInput {
    pub(super) fn new(
        plan: engine::PreparedInsert,
        path: Option<String>,
        csv: bool,
        encoding: String,
    ) -> Self {
        Self {
            plan,
            path,
            csv,
            encoding,
            temporary: false,
            data: Vec::new(),
        }
    }

    pub fn width(&self) -> usize {
        self.plan.copy_width()
    }

    pub fn push(&mut self, data: &[u8]) -> Result<(), SqlError> {
        if data.len() > MAX_BYTES.saturating_sub(self.data.len()) {
            return Err(SqlError::new("54000", "COPY input exceeds 8 MiB limit"));
        }
        self.data.extend_from_slice(data);
        Ok(())
    }

    pub(super) fn finish(self) -> Result<(engine::PreparedInsert, Rows), SqlError> {
        let text = super::encoding::convert(&self.data, &self.encoding).map_err(|mut error| {
            let line = failed_record(&self.data, &self.encoding, self.csv);
            error.context = Some(format!("COPY {}, line {line}", self.plan.copy_target()).into());
            error
        })?;
        let rows = if self.csv {
            decode_csv(&text, self.width())?
        } else {
            decode(text.as_bytes(), self.width())?
        };
        Ok((self.plan, rows))
    }
}

// Conversion normally runs once for all frames. On failure, locate the
// offending logical record. All supported encodings preserve ASCII delimiters.
fn failed_record(data: &[u8], encoding: &str, csv: bool) -> usize {
    let mut start = 0;
    let mut line = 1;
    let mut quoted = false;
    let mut i = 0;
    while i < data.len() {
        let byte = data[i];
        i += 1;
        match byte {
            b'"' if csv => quoted = !quoted,
            b'\\' if !csv => i += 1,
            b'\r' | b'\n' if !quoted => {
                if byte == b'\r' && data.get(i) == Some(&b'\n') {
                    i += 1;
                }
                let record = &data[start..i];
                if (!record.is_ascii() || record.contains(&0))
                    && super::encoding::convert(record, encoding).is_err()
                {
                    break;
                }
                start = i;
                line += 1;
            }
            _ => {}
        }
    }
    line
}

fn bad(message: &str) -> SqlError {
    SqlError::new("22P04", message)
}

fn field(raw: &[u8]) -> Result<Option<String>, SqlError> {
    if raw == b"\\N" {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let mut c = raw[i];
        i += 1;
        if c == b'\\' && i == raw.len() {
            break;
        }
        if c == b'\\' {
            c = raw[i];
            i += 1;
            c = match c {
                b'b' => 8,
                b'f' => 12,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'v' => 11,
                b'0'..=b'7' => {
                    let mut value = c - b'0';
                    for _ in 0..2 {
                        if i < raw.len() && (b'0'..=b'7').contains(&raw[i]) {
                            value = value.wrapping_mul(8).wrapping_add(raw[i] - b'0');
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    value
                }
                b'x' if i < raw.len() && raw[i].is_ascii_hexdigit() => {
                    let mut value = 0_u8;
                    for _ in 0..2 {
                        if i < raw.len() && raw[i].is_ascii_hexdigit() {
                            value = value * 16 + (raw[i] as char).to_digit(16).unwrap() as u8;
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    value
                }
                other => other,
            };
        }
        out.push(c);
    }
    if out.contains(&0) {
        return Err(SqlError::new(
            "22021",
            "invalid byte sequence for encoding UTF8: 0x00",
        ));
    }
    String::from_utf8(out)
        .map(Some)
        .map_err(|_| SqlError::new("22021", "COPY field is not valid UTF8"))
}

fn decode(data: &[u8], width: usize) -> Result<Vec<Vec<Option<String>>>, SqlError> {
    // Input encoding is validated before escape decoding, as in PostgreSQL.
    std::str::from_utf8(data)
        .map_err(|_| SqlError::new("22021", "COPY input is not valid UTF8"))?;
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let (mut start, mut line_start, mut i) = (0, 0, 0);
    let mut newline = None;
    while i < data.len() {
        match data[i] {
            b'\\' => {
                if data.get(i + 1) == Some(&b'.') {
                    if i != line_start || !matches!(data.get(i + 2), Some(b'\n' | b'\r')) {
                        return Err(bad("end-of-copy marker is not alone on its line"));
                    }
                    let ending = if data.get(i + 2) == Some(&b'\n') {
                        1
                    } else if data.get(i + 3) == Some(&b'\n') {
                        2
                    } else {
                        3
                    };
                    if newline.is_some_and(|previous| previous != ending) {
                        return Err(bad(
                            "end-of-copy marker does not match previous newline style",
                        ));
                    }
                    return Ok(rows);
                }
                i += if i + 1 < data.len() { 2 } else { 1 };
            }
            b'\t' => {
                row.push(field(&data[start..i])?);
                if row.len() >= width {
                    return Err(bad("extra data after last expected column"));
                }
                i += 1;
                start = i;
            }
            b'\n' | b'\r' => {
                let ending = if data[i] == b'\n' {
                    1
                } else if data.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    3
                };
                if newline.is_some_and(|previous| previous != ending) {
                    return Err(bad("inconsistent COPY newline style"));
                }
                newline = Some(ending);
                row.push(field(&data[start..i])?);
                append(&mut rows, std::mem::take(&mut row), width)?;
                i += if ending == 2 { 2 } else { 1 };
                start = i;
                line_start = i;
            }
            _ => i += 1,
        }
    }
    if start < data.len() || !row.is_empty() {
        row.push(field(&data[start..])?);
        append(&mut rows, row, width)?;
    }
    Ok(rows)
}

fn decode_csv(text: &str, width: usize) -> Result<Rows, SqlError> {
    let mut rows = Vec::new();
    let mut chars = text.chars().peekable();
    let mut ending = None;
    while chars.peek().is_some() {
        let mut row = Vec::new();
        loop {
            if row.len() == width {
                return Err(bad("extra data after last expected column"));
            }
            let mut value = String::new();
            let mut quoted = false;
            let mut in_quotes = false;
            let delimiter = loop {
                match chars.next() {
                    Some('"') if in_quotes && chars.peek() == Some(&'"') => {
                        chars.next();
                        value.push('"');
                    }
                    Some('"') => {
                        quoted = true;
                        in_quotes = !in_quotes;
                    }
                    Some(ch @ (',' | '\n' | '\r')) if !in_quotes => break Some(ch),
                    Some(ch) => value.push(ch),
                    None if in_quotes => return Err(bad("unterminated CSV quoted field")),
                    None => break None,
                }
            };
            row.push((quoted || !value.is_empty()).then_some(value));
            if delimiter == Some(',') {
                continue;
            }
            if let Some(ch) = delimiter {
                let crlf = ch == '\r' && chars.next_if_eq(&'\n').is_some();
                let style = (ch, crlf);
                if ending.replace(style).is_some_and(|prior| prior != style) {
                    return Err(bad("inconsistent COPY newline style"));
                }
            }
            append(&mut rows, row, width)?;
            break;
        }
    }
    Ok(rows)
}

fn append(
    rows: &mut Vec<Vec<Option<String>>>,
    row: Vec<Option<String>>,
    width: usize,
) -> Result<(), SqlError> {
    if row.len() != width {
        return Err(bad("missing data for column"));
    }
    if rows.len() >= MAX_ROWS {
        return Err(SqlError::new("54000", "COPY row limit exceeded"));
    }
    rows.push(row);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_and_field_boundaries_are_explicit() {
        assert_eq!(
            decode(b"\\N\t\\\\N\n", 2).unwrap(),
            vec![vec![None, Some("\\N".into())]]
        );
        assert_eq!(
            decode(b"a\\\nb\n", 1).unwrap(),
            vec![vec![Some("a\nb".into())]]
        );
        assert_eq!(
            decode(b"tail\\", 1).unwrap(),
            vec![vec![Some("tail".into())]]
        );
        assert_eq!(decode(b"a\tb\n", 1).unwrap_err().code, "22P04");
        assert_eq!(decode(b"a\n", 2).unwrap_err().code, "22P04");
        assert_eq!(decode(b"\\x00\n", 1).unwrap_err().code, "22021");
        assert_eq!(decode(b"\\377\n", 1).unwrap_err().code, "22021");
    }

    #[test]
    fn copy_limits_bound_retained_input_and_rows() {
        let mut catalog = super::super::Catalog::default();
        super::super::run("CREATE TABLE copy_bounds (value text)", &mut catalog).unwrap();
        let name = super::super::relation::RelationName::new(None, "copy_bounds".into());
        let plan = engine::prepare_insert(name, None, vec![], &catalog, &[]).unwrap();
        let mut input = CopyInput::new(plan, None, false, "UTF8".into());
        input.push(&vec![b'a'; MAX_BYTES]).unwrap();
        assert_eq!(input.push(b"x").unwrap_err().code, "54000");
        assert_eq!(input.data.len(), MAX_BYTES);
        assert_eq!(decode(&b"a\n".repeat(MAX_ROWS), 1).unwrap().len(), MAX_ROWS);
        assert_eq!(
            decode(&b"a\n".repeat(MAX_ROWS + 1), 1).unwrap_err().code,
            "54000"
        );
    }
}
