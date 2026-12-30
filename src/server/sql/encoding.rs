use super::{
    bind::{Bound, Kind, coerce_with_context},
    functions::Function,
    types::*,
};

pub(super) fn bind(
    function: Function,
    a: Bound,
    b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let binary = matches!(a.ty, Type::Bytea) || matches!(b.ty, Type::Bytea);
    if function == Function::Position && !binary && (a.ty.is_bits() || b.ty.is_bits()) {
        return super::bits::bind("position", vec![a, b], position, context);
    }
    let text = |ty: Type| {
        matches!(
            ty.domain_base().string_cast_type(),
            Type::Unknown | Type::Text | Type::Name | Type::Scalar(super::discovery::Kind::Bpchar)
        )
    };
    let (left, right, ty) = match function {
        Function::ConvertTo if text(a.ty) && text(b.ty) => (Type::Text, Type::Name, Type::Bytea),
        Function::ConvertFrom if matches!(a.ty, Type::Bytea | Type::Unknown) && text(b.ty) => {
            (Type::Bytea, Type::Name, Type::Text)
        }
        Function::Position | Function::StrPos
            if (text(a.ty) || a.ty == Type::Char) && (text(b.ty) || b.ty == Type::Char) =>
        {
            (Type::Text, Type::Text, Type::Int4)
        }
        Function::Position
            if binary
                && [a.ty, b.ty]
                    .iter()
                    .all(|ty| matches!(ty, Type::Bytea | Type::Unknown)) =>
        {
            (Type::Bytea, Type::Bytea, Type::Int4)
        }
        Function::Position | Function::StrPos => {
            let name = if function == Function::Position {
                "pg_catalog.position"
            } else {
                "strpos"
            };
            return Err(SqlError::new("42883", format!("function {name}({}, {}) does not exist",a.ty.display_name(),b.ty.display_name())).at(position)
                .hint("No function matches the given name and argument types. You might need to add explicit type casts."));
        }
        _ => {
            return Err(
                SqlError::new("42883", "function does not exist for these types").at(position),
            );
        }
    };
    Ok(Bound {
        kind: Kind::Encoding(
            function,
            Box::new(coerce_with_context(a, left, context)?),
            Box::new(coerce_with_context(b, right, context)?),
        ),
        ty,
        label: super::functions::name_for_oid(function as u32)
            .unwrap()
            .into(),
    })
}

pub(super) fn evaluate(function: Function, a: Value, b: Value) -> Result<Value> {
    match (function, a, b) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        (Function::Position, Value::Bytes(haystack), Value::Bytes(needle)) => {
            let offset = memchr::memmem::find(&haystack, &needle);
            Ok(Value::Integer(offset.map_or(0, |index| index as i64 + 1)))
        }
        (Function::Position | Function::StrPos, Value::Text(haystack), Value::Text(needle)) => {
            Ok(Value::Integer(haystack.find(&needle).map_or(0, |index| {
                haystack[..index].chars().count() as i64 + 1
            })))
        }
        (Function::ConvertTo, Value::RawText(b), Value::Text(name)) => {
            encode(&convert(&b, "UTF8")?, &name).map(Value::Bytes)
        }
        (Function::ConvertTo, Value::Text(text), Value::Text(name)) => {
            encode(&text, &name).map(Value::Bytes)
        }
        (Function::ConvertFrom, Value::Bytes(bytes), Value::Text(name)) => {
            convert(&bytes, &name).map(Value::Text)
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid encoding function arguments",
        )),
    }
}

pub(crate) fn convert(bytes: &[u8], name: &str) -> Result<String> {
    let normalized: String = name
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_lowercase() as char)
        .collect();
    match normalized.as_str() {
        "utf8" | "unicode" => {
            let nul = bytes.iter().position(|&byte| byte == 0);
            let text = std::str::from_utf8(bytes).map_err(|error| {
                let bad = &bytes
                    [nul.map_or(error.valid_up_to(), |index| index.min(error.valid_up_to()))..];
                let width = match bad[0] {
                    0xc0..=0xdf => 2,
                    0xe0..=0xef => 3,
                    0xf0..=0xf7 => 4,
                    _ => 1,
                };
                invalid("UTF8", &bad[..width.min(bad.len())])
            })?;
            if nul.is_some() {
                return Err(invalid("UTF8", &[0]));
            }
            Ok(text.to_owned())
        }
        "euckr" => euc_kr(bytes),
        "eucjp" => euc_jp(bytes),
        "latin1" | "iso88591" => {
            if bytes.contains(&0) {
                return Err(invalid("LATIN1", &[0]));
            }
            // ISO-8859-1 maps C1 controls directly, unlike Windows-1252.
            Ok(bytes.iter().copied().map(char::from).collect())
        }
        _ => Err(SqlError::new(
            "0A000",
            "only UTF8, EUC_KR, LATIN1 and EUC_JP conversion is supported",
        )),
    }
}

fn euc_kr(bytes: &[u8]) -> Result<String> {
    // The WHATWG decoder also accepts UHC extensions. Validate both bytes
    // against PostgreSQL's narrower EUC range before doing any conversion.
    let mut input = bytes;
    while let Some((&lead, rest)) = input.split_first() {
        input = match (lead, rest) {
            (1..=127, _) => rest,
            (0xa1..=0xfe, [0xa1..=0xfe, tail @ ..]) => tail,
            _ => {
                let width = if lead.is_ascii() { 1 } else { 2 };
                return Err(invalid("EUC_KR", &input[..width.min(input.len())]));
            }
        };
    }
    // PostgreSQL's EUC_KR table includes the Korean postal symbol added
    // at A2E8, absent from the WHATWG index. Split only at character boundaries.
    let mut text = String::with_capacity(bytes.len());
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii() {
            i += 1;
        } else {
            if bytes[i..].starts_with(&[0xa2, 0xe8]) {
                decode_chunk(&bytes[start..i], &mut text)?;
                text.push('\u{327e}');
                start = i + 2;
            }
            i += 2;
        }
    }
    decode_chunk(&bytes[start..], &mut text)?;
    Ok(text)
}

fn decode_chunk(bytes: &[u8], text: &mut String) -> Result<()> {
    let decoded = encoding_rs::EUC_KR
        .decode_without_bom_handling_and_without_replacement(bytes)
        .ok_or_else(|| SqlError::new("22P05", "character has no equivalent in UTF8"))?;
    text.push_str(&decoded);
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn invalid(name: &str, bytes: &[u8]) -> SqlError {
    SqlError::new(
        "22021",
        format!(
            "invalid byte sequence for encoding \"{name}\": {}",
            hex(bytes)
        ),
    )
}

fn jp_width(lead: u8) -> usize {
    match lead {
        0..=127 => 1,
        0x8f => 3,
        _ => 2,
    }
}

// PostgreSQL's JIS X 0212 extension rows from euc_jp_to_utf8.map (see encoding/COPYRIGHT).
// WHATWG places vendor extensions in other rows of JIS X 0208.
const JP_F3: &str = "ⅰⅱⅲⅳⅴⅵⅶⅷⅸⅹⅠⅡ";
const JP_F4: &str = concat!(
    "ⅢⅣⅤⅥⅦⅧⅨⅩ＇＂㈱№℡炻仼僴凬匇匤﨎咊坙﨏塚增寬峵嵓﨑德悅",
    "愠敎昻晥晴朗栁﨓﨔橫櫢淸淲瀨凞猪甁皂皞益礰礼神祥福竧靖精綠緖羽荢",
    "﨟薰蘒﨡蠇諸譿賴赶﨣﨤逸郞都鄕﨧﨨閒隆﨩霻靍靑飯飼館馞髙魲鶴黑"
);

fn euc_jp(bytes: &[u8]) -> Result<String> {
    // pg_convert verifies the entire source before looking up any mappings.
    let mut rest = bytes;
    while let Some(&lead) = rest.first() {
        let width = jp_width(lead);
        match rest {
            [1..=127, ..]
            | [0x8e, 0xa1..=0xdf, ..]
            | [0x8f, 0xa1..=0xfe, 0xa1..=0xfe, ..]
            | [0xa1..=0xfe, 0xa1..=0xfe, ..] => rest = &rest[width..],
            _ => return Err(invalid("EUC_JP", &rest[..width.min(rest.len())])),
        }
    }
    let mut text = String::with_capacity(bytes.len());
    let mut decoder = encoding_rs::EUC_JP.new_decoder_without_bom_handling();
    rest = bytes;
    while let Some(&lead) = rest.first() {
        let raw;
        (raw, rest) = rest.split_at(jp_width(lead));
        let unmapped = || {
            SqlError::new(
                "22P05",
                format!(
                    "character with byte sequence {} in encoding \"EUC_JP\" has no equivalent in encoding \"UTF8\"",
                    hex(raw)
                ),
            )
        };
        match *raw {
            [ascii] => text.push(char::from(ascii)),
            [0xf9..=0xfc, _] | [0x8f, 0xa2, 0xb7] => return Err(unmapped()),
            [0x8f, 0xa2, 0xc3] => text.push('\u{ffe4}'),
            [0x8f, 0xf3, b @ 0xf3..=0xfe] => text.push(
                JP_F3
                    .chars()
                    .nth(usize::from(b - 0xf3))
                    .ok_or_else(unmapped)?,
            ),
            [0x8f, 0xf4, b] => text.push(
                JP_F4
                    .chars()
                    .nth(usize::from(b - 0xa1))
                    .ok_or_else(unmapped)?,
            ),
            _ => {
                text.reserve(4);
                let (result, _) =
                    decoder.decode_to_string_without_replacement(raw, &mut text, false);
                if result != encoding_rs::DecoderResult::InputEmpty {
                    return Err(unmapped());
                }
            }
        }
    }
    Ok(text)
}

#[test]
fn copy_encoding_bytes_and_diagnostics() {
    let raw = "あ".as_bytes();
    assert_eq!(convert(raw, "LATIN1").unwrap(), "ã\u{81}\u{82}");
    let err = convert(raw, "EUC_JP").unwrap_err();
    assert_eq!(err.code, "22021");
    assert_eq!(
        err.message,
        "invalid byte sequence for encoding \"EUC_JP\": 0xe3 0x81"
    );
}

#[test]
fn japanese_mapping_boundaries() {
    assert_eq!(JP_F3.chars().count(), 12);
    assert_eq!(JP_F4.chars().count(), 94);
    assert_eq!(
        convert(b"\x8e\xb1\xa4\xa2\x8f\xf4\xfe", "euc-jp").unwrap(),
        "ｱあ黑"
    );
    assert_eq!(convert(b"\xf9\xa1", "EUC_JP").unwrap_err().code, "22P05");
    assert_eq!(
        convert(b"\xf9\xa1\x8f", "EUC_JP").unwrap_err().code,
        "22021"
    );
}

// PostgreSQL uses the lowest EUC_JP code for duplicate mappings and also
// accepts U+00A6 as an alias of U+FFE4. Build the inverse only for clients
// requesting non-ASCII EUC_JP output.
fn jp_code(c: char) -> Option<u32> {
    use std::collections::HashMap;
    static CODES: std::sync::OnceLock<HashMap<char, u32>> = std::sync::OnceLock::new();
    CODES
        .get_or_init(|| {
            let mut codes = HashMap::new();
            let mut add = |bytes: &[u8]| {
                if let Ok(text) = euc_jp(bytes) {
                    let code = bytes.iter().fold(0, |n, &byte| n * 256 + u32::from(byte));
                    codes.entry(text.chars().next().unwrap()).or_insert(code);
                }
            };
            for b in 0xa1..=0xdf {
                add(&[0x8e, b]);
            }
            for a in 0xa1..=0xfe {
                for b in 0xa1..=0xfe {
                    add(&[a, b]);
                }
            }
            for a in 0xa1..=0xfe {
                for b in 0xa1..=0xfe {
                    add(&[0x8f, a, b]);
                }
            }
            codes.insert('\u{a6}', 0x8fa2c3);
            codes
        })
        .get(&c)
        .copied()
}

pub(crate) fn utf8(name: &str) -> bool {
    matches!(name, "UTF8" | "UNICODE")
}

// The wire layer supplies the canonical setting name.
pub(crate) fn encode(text: &str, name: &str) -> Result<Vec<u8>> {
    if utf8(name) {
        return Ok(text.as_bytes().to_vec());
    }
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let unmapped = || {
            SqlError::new(
                "22P05",
                format!(
                    "character with byte sequence {} in encoding \"UTF8\" has no equivalent in encoding \"{name}\"",
                    hex(c.encode_utf8(&mut [0; 4]).as_bytes())
                ),
            )
        };
        match name {
            "LATIN1" => out.push(u8::try_from(c).map_err(|_| unmapped())?),
            "EUC_JP" if c.is_ascii() => out.push(c as u8),
            "EUC_JP" => {
                let code = jp_code(c).ok_or_else(unmapped)?.to_be_bytes();
                out.extend_from_slice(if code[1] == 0 { &code[2..] } else { &code[1..] });
            }
            _ => return Err(SqlError::new("0A000", "unsupported client encoding")),
        }
    }
    Ok(out)
}

// Validate RETURNING values before autocommit publishes any changes.
pub(super) fn check_output(
    output: &super::Output,
    name: &str,
    context: EvaluationContext,
) -> Result<()> {
    if !utf8(name) {
        let context = context.with_relations(&output.relations);
        for column in &output.columns {
            encode(&column.name, name)?;
        }
        for value in output.rows.iter().flatten() {
            if let Value::RawText(b) = value {
                convert(b, "UTF8")?;
            }
            if let Some(text) = value.wire_with_context(context) {
                encode(&text, name)?;
            }
        }
    }
    Ok(())
}

#[test]
fn postgres_japanese_inverse_uses_canonical_codes() {
    // Ⅰ has both a two-byte code and a three-byte extension code.
    assert_eq!(
        encode("Ⅰ¦￤黑", "EUC_JP").unwrap(),
        b"\xad\xb5\x8f\xa2\xc3\x8f\xa2\xc3\x8f\xf4\xfe"
    );
    assert_eq!(encode("東京", "LATIN1").unwrap_err().code, "22P05");
    assert_eq!(encode("café\u{80}", "LATIN1").unwrap(), b"caf\xe9\x80");
}
