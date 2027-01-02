use super::{
    SqlError, engine,
    parser::{CopyHeader, CsvOptions},
};

pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 10000;
type Rows = Vec<Vec<Option<String>>>;

// Match the source field before text escape processing or CSV unquoting.
// Keep marker positions separate from data so user text cannot impersonate
// a DEFAULT expression after decoding.
#[derive(Default)]
struct InputFields<'a> {
    columns: Vec<&'a str>,
    marker: Option<String>,
    positions: Vec<(usize, usize)>,
}
impl InputFields<'_> {
    fn text(&mut self, raw: &[u8], row: usize, col: usize) -> Result<Option<String>, SqlError> {
        if self.marker.as_deref().map(str::as_bytes) == Some(raw) {
            self.positions.push((row, col));
            Ok(None)
        } else {
            field(raw)
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct CopyProgress {
    pub file: bool,
    pub bytes: usize,
    pub total: usize,
    pub skipped: usize,
    pub excluded: usize,
}

pub struct CopyInput {
    pub(super) plan: engine::PreparedInsert,
    pub path: Option<String>,
    pub(super) temporary: bool,
    pub(super) binary: bool,
    csv: Option<CsvOptions>,
    header: CopyHeader,
    encoding: String,
    data: Vec<u8>,
}

impl CopyInput {
    pub(super) fn new(
        plan: engine::PreparedInsert,
        path: Option<String>,
        csv: bool,
        encoding: String,
        header: CopyHeader,
        dialect: CsvOptions,
    ) -> Self {
        Self {
            plan,
            path,
            csv: csv.then_some(dialect),
            header,
            encoding,
            temporary: false,
            binary: false,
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

    pub(super) fn finish(mut self) -> Result<(engine::PreparedInsert, Rows), SqlError> {
        if self.binary {
            let rows = decode_binary(&self.data, &self.plan.copy_types())?;
            self.plan.copy_marked(Vec::new(), self.data.len());
            return Ok((self.plan, rows));
        }
        let text = super::encoding::convert(&self.data, &self.encoding).map_err(|mut error| {
            let line = failed_record(&self.data, &self.encoding, self.csv);
            error.context = Some(format!("COPY {}, line {line}", self.plan.copy_target()).into());
            error
        })?;
        let mut body = text.as_str();
        let mut newline = None;
        if self.header != CopyHeader::None {
            let (len, end, count) = record(body.as_bytes(), self.csv);
            let raw = &body[..len];
            if self.csv.is_none() && self.header == CopyHeader::Skip && raw == r"\." && end > len {
                return Ok((self.plan, Vec::new()));
            }
            if self.header == CopyHeader::Match {
                check_header(raw, count, self.csv, &self.plan).map_err(|mut e| {
                    let mut n = raw.len().min(100);
                    while !raw.is_char_boundary(n) {
                        n -= 1;
                    }
                    let ellipsis = if n < raw.len() { "..." } else { "" };
                    e.context = Some(
                        format!(
                            "COPY {}, line 1: \"{}{ellipsis}\"",
                            self.plan.copy_target(),
                            &raw[..n]
                        )
                        .into(),
                    );
                    e
                })?;
            }
            newline = body.as_bytes().get(len).map(|&b| (b, end - len == 2));
            body = &body[end..];
        }
        let mut defaults = InputFields {
            marker: self.plan.copy_marker(),
            columns: self.plan.copy_columns().collect(),
            ..Default::default()
        };
        let rows = if let Some(options) = self.csv {
            decode_csv(body, self.width(), options, newline, &mut defaults)?
        } else {
            decode_text(
                body.as_bytes(),
                self.width(),
                newline,
                Some(self.plan.copy_target()),
                &mut defaults,
            )?
        };
        self.plan.copy_marked(defaults.positions, self.data.len());
        Ok((self.plan, rows))
    }
}

fn decode_binary(mut data: &[u8], types: &[super::Type]) -> Result<Rows, SqlError> {
    fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8], SqlError> {
        let (field, rest) = data
            .split_at_checked(n)
            .ok_or_else(|| bad("unexpected EOF in COPY data"))?;
        *data = rest;
        Ok(field)
    }
    fn read_i32(data: &mut &[u8]) -> Result<i32, SqlError> {
        Ok(i32::from_be_bytes(take(data, 4)?.try_into().unwrap()))
    }
    if take(&mut data, 11)? != b"PGCOPY\n\xff\r\n\0" {
        return Err(bad("COPY file signature not recognized"));
    }
    if read_i32(&mut data)? & !0xffff != 0 {
        return Err(bad("unrecognized critical flags in COPY file header"));
    }
    let ext = usize::try_from(read_i32(&mut data)?)
        .map_err(|_| bad("invalid COPY header extension length"))?;
    take(&mut data, ext)?;
    let mut rows = Vec::new();
    loop {
        let width = i16::from_be_bytes(take(&mut data, 2)?.try_into().unwrap());
        if width == -1 {
            return if data.is_empty() {
                Ok(rows)
            } else {
                Err(bad("received copy data after EOF marker"))
            };
        }
        if usize::try_from(width).ok() != Some(types.len()) {
            return Err(bad("wrong number of fields in COPY data"));
        }
        let mut row = Vec::with_capacity(types.len());
        for &ty in types {
            let len = read_i32(&mut data)?;
            row.push(if len == -1 {
                None
            } else {
                let len = usize::try_from(len).map_err(|_| bad("invalid COPY field size"))?;
                Some(binary_value(ty, take(&mut data, len)?)?)
            });
        }
        append(&mut rows, row, types.len(), &[])?;
    }
}

fn binary_value(ty: super::Type, bytes: &[u8]) -> Result<String, SqlError> {
    use super::{Type, discovery::Kind};
    let size = || SqlError::new("22P03", "invalid binary field length");
    macro_rules! number {
        ($t:ty) => {
            <$t>::from_be_bytes(bytes.try_into().map_err(|_| size())?).to_string()
        };
    }
    Ok(match ty {
        Type::Int2 => number!(i16),
        Type::Int4 => number!(i32),
        Type::Int8 => number!(i64),
        Type::Float4 => number!(f32),
        Type::Float8 => number!(f64),
        Type::Bool => match bytes {
            [v] => (*v != 0).to_string(),
            _ => return Err(size()),
        },
        Type::Text | Type::Varchar(_) | Type::Name => {
            if bytes.contains(&0) {
                return Err(SqlError::new("22021", "invalid zero byte in COPY field"));
            }
            std::str::from_utf8(bytes)
                .map_err(|_| SqlError::new("22021", "invalid UTF8 in COPY field"))?
                .to_owned()
        }
        Type::Scalar(Kind::Point) => {
            if bytes.len() != 16 {
                return Err(size());
            }
            let x = f64::from_be_bytes(bytes[..8].try_into().unwrap());
            let y = f64::from_be_bytes(bytes[8..].try_into().unwrap());
            format!("({x},{y})")
        }
        _ => return Err(SqlError::new("0A000", "unsupported binary COPY type")),
    })
}

// Scan one logical record. Count fields here so even an oversized header
// can report its actual width without allocating one String per delimiter.
fn record(data: &[u8], csv: Option<CsvOptions>) -> (usize, usize, usize) {
    let mut quoted = false;
    let mut count = 1;
    let mut i = 0;
    while i < data.len() {
        let byte = data[i];
        if let Some(o) = csv {
            if quoted
                && byte == o.escape
                && data
                    .get(i + 1)
                    .is_some_and(|&b| b == o.quote || b == o.escape)
            {
                i += 2;
                continue;
            }
            if byte == o.quote {
                quoted = !quoted;
            } else if !quoted && byte == b',' {
                count += 1;
            }
        } else if byte == b'\\' {
            i += 2;
            continue;
        } else if byte == b'\t' {
            count += 1;
        }
        if !quoted && matches!(byte, b'\r' | b'\n') {
            let crlf = byte == b'\r' && data.get(i + 1) == Some(&b'\n');
            return (i, i + 1 + usize::from(crlf), count);
        }
        i += 1;
    }
    (data.len(), data.len(), count)
}

fn check_header(
    raw: &str,
    count: usize,
    csv: Option<CsvOptions>,
    plan: &engine::PreparedInsert,
) -> Result<(), SqlError> {
    let width = plan.copy_width();
    if count != width {
        return Err(bad(&format!(
            "wrong number of fields in header line: got {count}, expected {width}"
        )));
    }
    // Normalize the terminator to also decode a last empty field at EOF.
    let line = format!("{raw}\n");
    let header = if let Some(options) = csv {
        decode_csv(&line, width, options, None, &mut InputFields::default())?
    } else {
        decode_text(
            line.as_bytes(),
            width,
            None,
            None,
            &mut InputFields::default(),
        )?
    };
    let fields = header.first().ok_or_else(|| bad("missing COPY header"))?;
    for (i, (name, expected)) in fields.iter().zip(plan.copy_columns()).enumerate() {
        if name.as_deref() != Some(expected) {
            let got = match name {
                Some(s) => format!("\"{s}\""),
                None => format!(
                    "null value (\"{}\")",
                    if csv.is_some() { "" } else { r"\N" }
                ),
            };
            return Err(bad(&format!(
                "column name mismatch in header line field {}: got {got}, expected \"{expected}\"",
                i + 1
            )));
        }
    }
    Ok(())
}

fn failed_record(mut data: &[u8], encoding: &str, csv: Option<CsvOptions>) -> usize {
    let mut line = 1;
    while !data.is_empty() {
        let (_, end, _) = record(data, csv);
        let (row, rest) = data.split_at(end);
        if (!row.is_ascii() || row.contains(&0)) && super::encoding::convert(row, encoding).is_err()
        {
            break;
        }
        data = rest;
        line += 1;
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

#[cfg(test)]
fn decode(data: &[u8], width: usize) -> Result<Rows, SqlError> {
    decode_text(data, width, None, None, &mut InputFields::default())
}

fn decode_text(
    data: &[u8],
    width: usize,
    header: Option<(u8, bool)>,
    target: Option<&str>,
    defaults: &mut InputFields<'_>,
) -> Result<Rows, SqlError> {
    // Input encoding is validated before escape decoding, as in PostgreSQL.
    std::str::from_utf8(data)
        .map_err(|_| SqlError::new("22021", "COPY input is not valid UTF8"))?;
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let (mut start, mut line_start, mut i) = (0, 0, 0);
    let mut newline = header.map(|(b, crlf)| {
        if b == b'\n' {
            1
        } else if crlf {
            2
        } else {
            3
        }
    });
    while i < data.len() {
        match data[i] {
            b'\\' => {
                if data.get(i + 1) == Some(&b'.') {
                    if i != line_start || !matches!(data.get(i + 2), Some(b'\n' | b'\r')) {
                        let mut error = bad("end-of-copy marker is not alone on its line");
                        if let Some(name) = target {
                            let line = rows.len() + 1 + usize::from(header.is_some());
                            error.context = Some(format!("COPY {name}, line {line}").into());
                        }
                        return Err(error);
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
                row.push(defaults.text(&data[start..i], rows.len(), row.len())?);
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
                row.push(defaults.text(&data[start..i], rows.len(), row.len())?);
                append(
                    &mut rows,
                    std::mem::take(&mut row),
                    width,
                    &defaults.columns,
                )?;
                i += if ending == 2 { 2 } else { 1 };
                start = i;
                line_start = i;
            }
            _ => i += 1,
        }
    }
    if start < data.len() || !row.is_empty() {
        row.push(defaults.text(&data[start..], rows.len(), row.len())?);
        append(&mut rows, row, width, &defaults.columns)?;
    }
    Ok(rows)
}

fn decode_csv(
    text: &str,
    width: usize,
    options: CsvOptions,
    newline: Option<(u8, bool)>,
    defaults: &mut InputFields<'_>,
) -> Result<Rows, SqlError> {
    let quote = char::from(options.quote);
    let escape = char::from(options.escape);
    let mut rows = Vec::new();
    let mut chars = text.chars().peekable();
    let mut ending = newline.map(|(b, crlf)| (char::from(b), crlf));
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
                    Some(ch)
                        if in_quotes
                            && ch == escape
                            && chars.peek().is_some_and(|&c| c == escape || c == quote) =>
                    {
                        value.push(chars.next().unwrap());
                    }
                    Some(ch) if ch == quote => {
                        quoted = true;
                        in_quotes = !in_quotes;
                    }
                    Some(ch @ (',' | '\n' | '\r')) if !in_quotes => break Some(ch),
                    Some(ch) => value.push(ch),
                    None if in_quotes => return Err(bad("unterminated CSV quoted field")),
                    None => break None,
                }
            };
            if !quoted && defaults.marker.as_deref() == Some(value.as_str()) {
                defaults.positions.push((rows.len(), row.len()));
                row.push(None);
            } else {
                row.push((quoted || !value.is_empty()).then_some(value));
            }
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
            append(&mut rows, row, width, &defaults.columns)?;
            break;
        }
    }
    Ok(rows)
}

fn append(
    rows: &mut Vec<Vec<Option<String>>>,
    row: Vec<Option<String>>,
    width: usize,
    columns: &[&str],
) -> Result<(), SqlError> {
    if row.len() != width {
        if let Some(name) = columns.get(row.len()) {
            return Err(bad(&format!(r#"missing data for column "{name}""#)));
        }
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
    fn binary_copy_bounds_and_truncation() {
        let mut file =
            b"PGCOPY\n\xff\r\n\0\0\0\0\0\0\0\0\0\0\x01\0\0\0\x04\0\0\0\x07\xff\xff".to_vec();
        let types = [crate::sql::Type::Int4];
        for n in 0..file.len() {
            assert!(decode_binary(&file[..n], &types).is_err());
        }
        assert_eq!(
            decode_binary(&file, &types).unwrap(),
            vec![vec![Some("7".into())]]
        );
        for i in [0, 11, 15, 19, 21] {
            let old = file[i];
            file[i] = 0x7f;
            assert!(decode_binary(&file, &types).is_err());
            file[i] = old;
        }
        file.push(0);
        assert!(decode_binary(&file, &types).is_err());
    }

    #[test]
    fn csv_custom_quote_and_escape_respect_embedded_newlines() {
        let opts = CsvOptions {
            quote: b'\'',
            escape: b'\\',
        };
        let input = "'un\\'ix\nx','a\\\\b'\n";
        assert_eq!(
            record(input.as_bytes(), Some(opts)),
            (input.len() - 1, input.len(), 2)
        );
        assert_eq!(
            decode_csv(input, 2, opts, None, &mut InputFields::default()).unwrap(),
            vec![vec![Some("un'ix\nx".into()), Some("a\\b".into())]]
        );
    }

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
        let mut input = CopyInput::new(
            plan,
            None,
            false,
            "UTF8".into(),
            CopyHeader::None,
            CsvOptions::default(),
        );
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
