use super::types::*;

const MAX_DEPTH: usize = 128;

pub(super) fn check_value(ty: Type) -> Result<()> {
    if matches!(
        ty,
        Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Text
            | Type::Varchar(_)
            | Type::Unknown
            | Type::Json
            | Type::Bool
    ) {
        return Ok(());
    }
    Err(SqlError::new("0A000", "unsupported JSON input type"))
}

pub(super) fn check_object(fields: &[super::bind::Bound]) -> Result<()> {
    for pair in fields.chunks_exact(2) {
        if !matches!(pair[0].ty, Type::Text | Type::Unknown | Type::Varchar(_)) {
            return Err(SqlError::new("0A000", "JSON keys require text"));
        }
        check_value(pair[1].ty)?;
    }
    Ok(())
}

pub(super) fn append(output: &mut String, value: Value) -> Result<()> {
    match value {
        Value::Text(text) => super::jsonb::write_string(&text, output),
        Value::Json(json) => output.push_str(&json),
        Value::Null => output.push_str("null"),
        Value::Integer(n) => output.push_str(&n.to_string()),
        Value::Bool(b) => output.push_str(if b { "true" } else { "false" }),
        _ => return Err(SqlError::new("XX000", "invalid JSON value")),
    }
    if output.len() >= 1024 * 1024 {
        return Err(SqlError::new("54000", "JSON result exceeds size limit"));
    }
    Ok(())
}

pub(super) fn row(
    record: &super::record::Record,
    ty: Option<Type>,
    context: EvaluationContext,
) -> Result<Value> {
    let descriptor = if let Some(Type::Composite(id)) = ty {
        Some(
            context
                .enums
                .and_then(|r| r.base.composites.get(&id))
                .filter(|d| d.len() == record.len())
                .ok_or_else(|| SqlError::new("42704", "missing record descriptor"))?,
        )
    } else {
        None
    };
    let mut output = String::from("{");
    for i in 0..record.len() {
        let (ty, value) = record.field(i + 1).expect("in bounds");
        check_value(ty)?;
        if i > 0 {
            output.push(',');
        }
        if let Some(fields) = descriptor {
            super::jsonb::write_string(&fields[i].0, &mut output);
        } else {
            output.push_str(&format!("\"f{}\"", i + 1));
        }
        output.push(':');
        append(&mut output, value.clone())?;
    }
    output.push('}');
    validate(&output)?;
    Ok(Value::Json(output))
}

pub(super) fn object(
    fields: &[super::bind::Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if fields.len() % 2 != 0 {
        return Err(SqlError::new(
            "22023",
            "argument list must have even number of elements",
        ));
    }
    let mut output = String::from("{");
    for (i, pair) in fields.chunks_exact(2).enumerate() {
        if i > 0 {
            output.push_str(", ");
        }
        let key = super::bind::evaluate(&pair[0], row, parameters, context)?;
        if key == Value::Null {
            return Err(SqlError::new(
                "22004",
                "null value not allowed for object key",
            ));
        }
        append(&mut output, key)?;
        output.push_str(" : ");
        append(
            &mut output,
            super::bind::evaluate(&pair[1], row, parameters, context)?,
        )?;
    }
    output.push('}');
    validate(&output)?;
    Ok(Value::Json(output))
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Json && target != Type::Json {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Json,
            Type::Json | Type::Jsonb | Type::Text | Type::Name
        ) | (
            Type::Unknown | Type::Text | Type::Name | Type::Jsonb,
            Type::Json
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn no_operator(left: Type, right: Type, op: &str, position: usize) -> Result<()> {
    if left != Type::Json && right != Type::Json {
        return Ok(());
    }
    let left = if left == Type::Unknown { right } else { left };
    let right = if right == Type::Unknown { left } else { right };
    Err(SqlError::new("42883", format!("operator does not exist: {} {op} {}", left.display_name(), right.display_name()))
        .at(position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."))
}

pub(super) fn with_context(mut error: SqlError, text: &str, end: usize) -> SqlError {
    if error.context.is_some() || !matches!(error.code, "22P02" | "22P05") {
        return error;
    }
    let end = (end..=text.len())
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(text.len());
    let prefix = &text[..end];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let start = prefix.rfind('\n').map_or(0, |p| p + 1);
    let mut offset = start.max(end.saturating_sub(49));
    while !text.is_char_boundary(offset) {
        offset += 1;
    }
    if offset - start <= 3 {
        offset = start;
    }
    let before = if offset == start { "" } else { "..." };
    let after = if end == text.len() || text[end..].starts_with(['\n', '\r']) {
        ""
    } else {
        "..."
    };
    error.context = Some(
        format!(
            "JSON data, line {line}: {before}{}{after}",
            &text[offset..end]
        )
        .into(),
    );
    error
}

// Extraction decodes all strings, including unselected fields. Keep the
// original value span for -> so whitespace, numbers and escapes survive.
pub(super) fn extract(text: &str, key: &Value, as_text: bool) -> Result<Value> {
    let mut parser = Parser::new(text, true);
    parser.next()?;
    let object = parser.token == Token::Object;
    if !object && parser.token != Token::Array {
        return Ok(Value::Null);
    }
    let mut target = match key {
        Value::Integer(index) if !object => Some(*index),
        _ => None,
    };
    if target.is_some_and(|i| i < 0) {
        let mut count = 0;
        let mut scan = Parser::new(text, false);
        scan.next()?;
        scan.next()?;
        while scan.token != Token::ArrayEnd {
            scan.value(1)?;
            count += 1;
            if scan.token == Token::Comma {
                scan.next()?;
            }
        }
        target = target.map(|i| i + count);
    }
    parser.next()?;
    let mut index = 0;
    let mut result = Value::Null;
    while !matches!(parser.token, Token::ObjectEnd | Token::ArrayEnd) {
        let selected = if object {
            let matched = matches!(key, Value::Text(name) if parser.decoded.as_ref() == Some(name));
            parser.next()?;
            parser.next()?;
            matched
        } else {
            target == Some(index)
        };
        let start = parser.start;
        let string = parser.token == Token::String;
        if selected && string && as_text {
            result = Value::Text(parser.decoded.replace(String::new()).unwrap());
        }
        parser.value(1)?;
        if selected && !(string && as_text) {
            let raw = text[start..parser.start].trim_end();
            result = if !as_text {
                Value::Json(raw.into())
            } else if raw == "null" {
                Value::Null
            } else {
                Value::Text(raw.into())
            };
        }
        if parser.token == Token::Comma {
            parser.next()?;
        }
        index += 1;
    }
    Ok(result)
}

pub fn validate(text: &str) -> Result<()> {
    let mut parser = Parser::new(text, false);
    parser.next()?;
    parser.value(0)?;
    if parser.token != Token::End {
        return Err(parser.expected("end of input"));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    End,
    Scalar,
    String,
    Object,
    Array,
    ObjectEnd,
    ArrayEnd,
    Colon,
    Comma,
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    start: usize,
    end: usize,
    token: Token,
    decoded: Option<String>,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str, decode: bool) -> Self {
        Self {
            text,
            pos: 0,
            start: 0,
            end: 0,
            token: Token::End,
            decoded: decode.then(String::new),
        }
    }

    fn error(&self, detail: impl Into<String>) -> SqlError {
        SqlError::new("22P02", "invalid input syntax for type json").detail(detail)
    }
    fn expected(&self, expected: &str) -> SqlError {
        if self.token == Token::End {
            self.error("The input string ended unexpectedly.")
        } else {
            self.error(format!(
                "Expected {expected}, but found \"{}\".",
                &self.text[self.start..self.end]
            ))
        }
    }
    fn invalid(&self) -> SqlError {
        let error = self.error(format!(
            "Token \"{}\" is invalid.",
            &self.text[self.start..self.pos]
        ));
        with_context(error, self.text, self.pos)
    }
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }
    fn digits(&mut self) -> bool {
        let start = self.pos;
        while self.byte().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
        self.pos != start
    }
    fn word(&mut self) {
        while self
            .byte()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 128)
        {
            self.pos += 1;
        }
    }
    fn next(&mut self) -> Result<()> {
        while self
            .byte()
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        {
            self.pos += 1;
        }
        self.start = self.pos;
        self.token = match self.byte() {
            None => Token::End,
            Some(b'{' | b'}' | b'[' | b']' | b':' | b',') => {
                let b = self.byte().unwrap();
                self.pos += 1;
                match b {
                    b'{' => Token::Object,
                    b'}' => Token::ObjectEnd,
                    b'[' => Token::Array,
                    b']' => Token::ArrayEnd,
                    b':' => Token::Colon,
                    _ => Token::Comma,
                }
            }
            Some(b'"') => {
                if let Some(decoded) = &mut self.decoded {
                    (*decoded, self.pos) = super::jsonb::decode_string(self.text, self.pos)?;
                } else {
                    self.string()?;
                }
                Token::String
            }
            Some(b'-' | b'0'..=b'9') => {
                if self.byte() == Some(b'-') {
                    self.pos += 1;
                }
                let mut valid = if self.byte() == Some(b'0') {
                    self.pos += 1;
                    true
                } else {
                    self.digits()
                };
                if self.byte() == Some(b'.') {
                    self.pos += 1;
                    valid &= self.digits();
                }
                if matches!(self.byte(), Some(b'e' | b'E')) {
                    self.pos += 1;
                    if matches!(self.byte(), Some(b'+' | b'-')) {
                        self.pos += 1;
                    }
                    valid &= self.digits();
                }
                let end = self.pos;
                self.word();
                valid &= end == self.pos;
                if !valid {
                    return Err(self.invalid());
                }
                Token::Scalar
            }
            Some(_) => {
                self.word();
                if self.pos == self.start {
                    self.pos += self.text[self.pos..].chars().next().unwrap().len_utf8();
                }
                if !matches!(&self.text[self.start..self.pos], "true" | "false" | "null") {
                    return Err(self.invalid());
                }
                Token::Scalar
            }
        };
        self.end = self.pos;
        Ok(())
    }
    fn string(&mut self) -> Result<()> {
        self.pos += 1;
        loop {
            match self.byte() {
                None => return Err(self.invalid()),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'\\') => {
                    self.pos += 1;
                    match self.byte() {
                        None => return Err(self.invalid()),
                        Some(b'u') => {
                            self.pos += 1;
                            for _ in 0..4 {
                                match self.byte() {
                                    None => return Err(self.invalid()),
                                    Some(b) if b.is_ascii_hexdigit() => self.pos += 1,
                                    Some(_) => {
                                        let error = self.error(
                                            "\"\\u\" must be followed by four hexadecimal digits.",
                                        );
                                        return Err(with_context(error, self.text, self.pos + 1));
                                    }
                                }
                            }
                        }
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                            self.pos += 1
                        }
                        Some(_) => {
                            return Err(self.error(format!(
                                "Escape sequence \"\\{}\" is invalid.",
                                self.text[self.pos..].chars().next().unwrap()
                            )));
                        }
                    }
                }
                Some(b) if b < 32 => {
                    return Err(
                        self.error(format!("Character with value 0x{b:02x} must be escaped."))
                    );
                }
                Some(_) => self.pos += self.text[self.pos..].chars().next().unwrap().len_utf8(),
            }
        }
    }
    fn value(&mut self, depth: usize) -> Result<()> {
        match self.token {
            Token::Scalar | Token::String => self.next(),
            Token::Object | Token::Array => {
                if depth == MAX_DEPTH {
                    return Err(SqlError::new("54001", "JSON nesting depth limit exceeded"));
                }
                let object = self.token == Token::Object;
                let end = if object {
                    Token::ObjectEnd
                } else {
                    Token::ArrayEnd
                };
                self.next()?;
                if self.token == end {
                    return self.next();
                }
                if object && self.token != Token::String {
                    return Err(self.expected("string or \"}\""));
                }
                loop {
                    if object {
                        if self.token != Token::String {
                            return Err(self.expected("string"));
                        }
                        self.next()?;
                        if self.token != Token::Colon {
                            return Err(self.expected("\":\""));
                        }
                        self.next()?;
                    }
                    self.value(depth + 1)?;
                    if self.token == end {
                        return self.next();
                    }
                    if self.token != Token::Comma {
                        return Err(self.expected(if object {
                            "\",\" or \"}\""
                        } else {
                            "\",\" or \"]\""
                        }));
                    }
                    self.next()?;
                }
            }
            _ => Err(self.expected("JSON value")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn payload_limits_and_operator_guards_apply_to_typed_json() {
        use crate::sql::{Catalog, parser, run};
        assert_eq!(
            crate::sql::parameters::validate(
                &[Type::Json],
                &[Value::Json(" ".repeat(1024 * 1024 + 1))]
            )
            .unwrap_err()
            .code,
            "54000"
        );
        let mut catalog = Catalog::default();
        run("CREATE TABLE json_budget (document json)", &mut catalog).unwrap();
        run("INSERT INTO json_budget VALUES ('null')", &mut catalog).unwrap();
        let parser::Statement::Select(query) =
            parser::parse("SELECT document FROM json_budget").unwrap()
        else {
            panic!("SELECT expected")
        };
        let size = catalog
            .snapshot_for_select(&query, 1 << 20)
            .unwrap()
            .payload_bytes();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, size - 1)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        run("DROP TABLE json_budget", &mut catalog).unwrap();
        run("CREATE TABLE json_budget (document json)", &mut catalog).unwrap();
        run(
            &format!(
                "INSERT INTO json_budget VALUES ('\"{}\"')",
                "x".repeat(1024)
            ),
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, size)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        for sql in [
            "SELECT NULL::json = NULL::json",
            "SELECT '{}'::json IN ('{}', '{}')",
            "SELECT NULLIF(NULL::json, NULL::json)",
            "SELECT GREATEST(NULL::json)",
            "SELECT DISTINCT NULL::json",
            "SELECT NULL::json ORDER BY 1",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42883", "{sql}");
        }
        let deep = format!("{}0{}", "[".repeat(129), "]".repeat(129));
        for sql in [
            format!("SELECT pg_input_is_valid('{deep}', 'json')"),
            format!("SELECT * FROM pg_input_error_info('{deep}', 'json')"),
        ] {
            assert_eq!(run(&sql, &mut catalog).err().unwrap().code, "54001");
        }
    }
    #[test]
    fn preserves_json_grammar_without_numeric_or_unicode_conversion() {
        for value in [
            "1e9999999999",
            "\"\\ud800\"",
            "\"\\u0000\"",
            "{\"a\":1,\"a\":2}",
            "[true,null,false, -0.00, \"é\"]",
        ] {
            validate(value).unwrap();
        }
        for value in [
            "01",
            "1.",
            "1e",
            "[1,]",
            "{\"a\":}",
            "\"\\uXX00\"",
            "\"\n\"",
        ] {
            assert_eq!(validate(value).unwrap_err().code, "22P02");
        }
        let deep = format!("{}0{}", "[".repeat(129), "]".repeat(129));
        assert_eq!(validate(&deep).unwrap_err().code, "54001");
        validate(&format!("{}0{}", "[".repeat(128), "]".repeat(128))).unwrap();
    }
}
