use super::{
    bind::{Bound, Kind, coerce_with_context},
    functions::Function,
    types::*,
};
mod bytes;

pub(super) fn bind_bit_overload(
    name: &str,
    mut args: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    // With an unknown first argument only an exact index type can
    // distinguish bit (integer) from bytea (bigint).
    let f = super::functions::named(name).expect("bit overload");
    if args.first().is_some_and(|a| a.ty == Type::Bytea) {
        return bind(f, name, args, context);
    }
    let valid_shape = match (f, args.as_slice()) {
        (Function::BitCount, [_]) | (Function::GetBit, [_, _]) => true,
        (Function::SetBit, [_, _, value]) => {
            matches!(value.ty, Type::Unknown | Type::Int2 | Type::Int4)
        }
        _ => false,
    };
    if valid_shape && args[0].ty == Type::Unknown {
        match args.get(1).map(|a| a.ty) {
            Some(Type::Int8) => return bind(f, name, args, context),
            Some(Type::Int4) => {
                let input = args.remove(0);
                args.insert(0, coerce_with_context(input, Type::Bit(None), context)?);
            }
            Some(Type::Int2 | Type::Unknown) | None => {
                let types = args
                    .iter()
                    .map(|a| a.ty.display_name())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(SqlError::new("42725", format!("function {name}({types}) is not unique"))
                    .hint("Could not choose a best candidate function. You might need to add explicit type casts.")
                    .at(position));
            }
            _ => {}
        }
    }
    super::bits::bind(name, args, position, context)
}

mod chars;

pub(super) fn bind(
    f: Function,
    name: &str,
    args: Vec<Bound>,
    context: BindingContext,
) -> Result<Bound> {
    let invalid = || {
        SqlError::new(
            "42883",
            format!("function {name} does not exist for these argument types"),
        )
    };
    let f = match (f, args.as_slice()) {
        (Function::ToBin | Function::ToOct | Function::ToHex, [arg]) => match arg.ty {
            Type::Int4 => f,
            Type::Int8 => match f {
                Function::ToBin => Function::ToBin64,
                Function::ToOct => Function::ToOct64,
                _ => Function::ToHex64,
            },
            Type::Unknown | Type::Int2 => {
                let ty = if arg.ty == Type::Int2 {
                    "smallint"
                } else {
                    "unknown"
                };
                return Err(SqlError::new("42725", format!("function {name}({ty}) is not unique"))
                    .hint("Could not choose a best candidate function. You might need to add explicit type casts."));
            }
            _ => return Err(invalid()),
        },
        _ => f,
    };
    let (types, result) = match (f, args.as_slice()) {
        (Function::UniStr, [_]) => (vec![Type::Text], Type::Text),
        (Function::Ascii, [_]) => (vec![Type::Text], Type::Int4),
        (Function::EncodingName, [_]) => (vec![Type::Int4], Type::Name),
        (Function::Convert, [_, _, _]) => (vec![Type::Bytea, Type::Name, Type::Name], Type::Bytea),
        (Function::Translate, [_, _, _]) => (vec![Type::Text; 3], Type::Text),
        (Function::Lpad | Function::Rpad, [_, _] | [_, _, _]) => {
            (vec![Type::Text, Type::Int4, Type::Text], Type::Text)
        }
        (Function::SplitPart, [_, _, _]) => (vec![Type::Text, Type::Text, Type::Int4], Type::Text),
        (Function::ToBin | Function::ToOct | Function::ToHex, [_]) => {
            (vec![Type::Int4], Type::Text)
        }
        (Function::ToBin64 | Function::ToOct64 | Function::ToHex64, [_]) => {
            (vec![Type::Int8], Type::Text)
        }
        (Function::LikeEscape, [pattern, escape]) => {
            let ty = if [pattern.ty, escape.ty].contains(&Type::Bytea) {
                Type::Bytea
            } else {
                Type::Text
            };
            (vec![ty, ty], ty)
        }
        (Function::Chr, [_]) => (vec![Type::Int4], Type::Text),
        (Function::RegexpMatch | Function::RegexpSplitToArray, [_, _] | [_, _, _]) => (
            vec![Type::Text; args.len()],
            Type::Array(super::array::Element::Text),
        ),
        (Function::RegexpCount, [_, _, ..]) if args.len() <= 4 => (
            vec![Type::Text, Type::Text, Type::Int4, Type::Text],
            Type::Int4,
        ),
        (Function::RegexpLike, [_, _] | [_, _, _]) => (vec![Type::Text; args.len()], Type::Bool),
        (Function::RegexpInstr, [_, _, ..]) if args.len() <= 7 => (
            vec![
                Type::Text,
                Type::Text,
                Type::Int4,
                Type::Int4,
                Type::Int4,
                Type::Text,
                Type::Int4,
            ],
            Type::Int4,
        ),
        (Function::RegexpSubstr, [_, _, ..]) if args.len() <= 6 => (
            vec![
                Type::Text,
                Type::Text,
                Type::Int4,
                Type::Int4,
                Type::Text,
                Type::Int4,
            ],
            Type::Text,
        ),
        (Function::Sha224 | Function::Sha256 | Function::Sha384 | Function::Sha512, [_]) => {
            (vec![Type::Bytea], Type::Bytea)
        }
        (Function::Crc32 | Function::Crc32c | Function::BitCount, [_]) => {
            (vec![Type::Bytea], Type::Int8)
        }
        (Function::GetByte, [_, _]) => (vec![Type::Bytea, Type::Int4], Type::Int4),
        (Function::SetByte, [_, _, _]) => (vec![Type::Bytea, Type::Int4, Type::Int4], Type::Bytea),
        (Function::GetBit, [_, _]) => (vec![Type::Bytea, Type::Int8], Type::Int4),
        (Function::SetBit, [_, _, _]) => (vec![Type::Bytea, Type::Int8, Type::Int4], Type::Bytea),
        (Function::Decode, [_, _]) => (vec![Type::Text, Type::Text], Type::Bytea),
        (Function::Encode, [_, _]) => (vec![Type::Bytea, Type::Text], Type::Text),
        (Function::Overlay, [a, b, _] | [a, b, _, _]) => {
            let ty = if a.ty == Type::Bytea || b.ty == Type::Bytea {
                Type::Bytea
            } else {
                Type::Text
            };
            let mut types = vec![ty, ty, Type::Int4];
            if args.len() == 4 {
                types.push(Type::Int4);
            }
            (types, ty)
        }
        (Function::Substr, [a, _] | [a, _, _]) => {
            let ty = if a.ty == Type::Bytea {
                Type::Bytea
            } else {
                Type::Text
            };
            let mut types = vec![ty, Type::Int4];
            if args.len() == 3 {
                types.push(Type::Int4);
            }
            (types, ty)
        }
        _ => return Err(invalid()),
    };
    let mut bound = Vec::new();
    for (arg, target) in args.into_iter().zip(types) {
        if arg.ty != target
            && arg.ty != Type::Unknown
            && !matches!(
                (arg.ty, target),
                (
                    Type::Name | Type::Varchar(_) | Type::Character(_),
                    Type::Text
                ) | (Type::Int2, Type::Int4)
                    | (Type::Int2 | Type::Int4, Type::Int8)
            )
        {
            return Err(invalid());
        }
        bound.push(coerce_with_context(arg, target, context)?);
    }
    Ok(Bound {
        kind: Kind::BinaryString(f, bound),
        ty: result,
        label: name.into(),
    })
}

pub(super) fn evaluate(f: Function, args: &[Value]) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    match (f, args) {
        (Function::RegexpMatch | Function::RegexpSplitToArray, _) => {
            super::text_search_fields::search::scalar(f, args)
        }
        (Function::EncodingName, [Value::Integer(id)]) => {
            Ok(Value::Text(super::conversion_catalog::encoding(*id).into()))
        }
        (Function::Convert, [Value::Bytes(data), Value::Text(src), Value::Text(dst)]) => {
            super::conversion_catalog::convert(data, src, dst).map(Value::Bytes)
        }
        (Function::Ascii, [Value::RawText(b)]) => super::raw_text::ascii(b),
        (Function::Ascii, [Value::Text(text)]) => {
            Ok(Value::Integer(text.chars().next().map_or(0, |c| c as i64)))
        }
        (Function::UniStr, [Value::Text(text)]) => super::unicode::unistr(text).map(Value::Text),
        (Function::Translate, [Value::Text(text), Value::Text(from), Value::Text(to)]) => {
            chars::translate(text, from, to).map(Value::Text)
        }
        (
            Function::Lpad | Function::Rpad,
            [Value::Text(text), Value::Integer(width), rest @ ..],
        ) => {
            let fill = match rest {
                [] => " ",
                [Value::Text(fill)] => fill,
                _ => return Err(SqlError::new("XX000", "invalid padding argument")),
            };
            chars::pad(text, *width, fill, f == Function::Lpad).map(Value::Text)
        }
        (Function::SplitPart, [Value::Text(text), Value::Text(separator), Value::Integer(n)]) => {
            Ok(Value::Text(split_part(text, separator, *n)?.to_owned()))
        }
        (Function::ToBin, [Value::Integer(n)]) => Ok(Value::Text(format!("{:b}", *n as u32))),
        (Function::ToOct, [Value::Integer(n)]) => Ok(Value::Text(format!("{:o}", *n as u32))),
        (Function::ToHex, [Value::Integer(n)]) => Ok(Value::Text(format!("{:x}", *n as u32))),
        (Function::ToBin64, [Value::Integer(n)]) => Ok(Value::Text(format!("{n:b}"))),
        (Function::ToOct64, [Value::Integer(n)]) => Ok(Value::Text(format!("{n:o}"))),
        (Function::ToHex64, [Value::Integer(n)]) => Ok(Value::Text(format!("{n:x}"))),
        (Function::LikeEscape, [Value::Text(pattern), Value::Text(escape)]) => {
            super::text_like::normalize(pattern.chars(), escape.chars()).map(Value::Text)
        }
        (Function::LikeEscape, [Value::Bytes(pattern), Value::Bytes(escape)]) => {
            super::text_like::normalize(pattern.iter().copied(), escape.iter().copied())
                .map(Value::Bytes)
        }
        (Function::Chr, [Value::Integer(n)]) => {
            if *n < 0 {
                return Err(SqlError::new("22023", "character number must be positive"));
            }
            if *n == 0 {
                return Err(SqlError::new("54000", "null character not permitted"));
            }
            let c = char::from_u32(*n as u32).ok_or_else(|| {
                let problem = if *n > 0x10ffff {
                    "too large"
                } else {
                    "not valid"
                };
                SqlError::new(
                    "54000",
                    format!("requested character {problem} for encoding: {n}"),
                )
            })?;
            Ok(Value::Text(c.to_string()))
        }
        (
            Function::RegexpCount
            | Function::RegexpInstr
            | Function::RegexpLike
            | Function::RegexpSubstr,
            [Value::Text(text), Value::Text(pattern), rest @ ..],
        ) => super::text_search_fields::search::evaluate(f, text, pattern, rest),
        (_, [Value::Bytes(data)]) => bytes::unary(f, data),
        (
            Function::GetBit | Function::SetBit | Function::GetByte | Function::SetByte,
            [Value::Bytes(data), Value::Integer(index), new @ ..],
        ) => bytes::access(f, data, *index, new),
        (Function::Decode, [Value::Text(text), Value::Text(format)]) => {
            if format.eq_ignore_ascii_case("hex") {
                super::bytea::input(&format!("\\x{text}")).map(Value::Bytes)
            } else if format.eq_ignore_ascii_case("escape") {
                super::bytea::escape(text)
                    .map(Value::Bytes)
                    .map_err(|_| SqlError::new("22023", "invalid input syntax for type bytea"))
            } else if format.eq_ignore_ascii_case("base64") {
                bytes::decode(text).map(Value::Bytes)
            } else {
                Err(bytes::unknown_encoding(format))
            }
        }
        (Function::Encode, [Value::Bytes(bytes), Value::Text(format)]) => {
            if format.eq_ignore_ascii_case("escape") {
                use std::fmt::Write;
                // Unlike bytea_output, encode preserves nonzero ASCII controls.
                let mut output = String::new();
                for &byte in bytes {
                    match byte {
                        0 | 128.. => write!(output, "\\{byte:03o}").expect("String write"),
                        b'\\' => output.push_str("\\\\"),
                        _ => output.push(char::from(byte)),
                    }
                    if output.len() > 32 * 1024 * 1024 {
                        return Err(SqlError::new(
                            "54000",
                            "encoded result exceeds 32 MiB limit",
                        ));
                    }
                }
                return Ok(Value::Text(output));
            }
            if format.eq_ignore_ascii_case("base64") {
                return bytes::encode(bytes).map(Value::Text);
            }
            if !format.eq_ignore_ascii_case("hex") {
                return Err(bytes::unknown_encoding(format));
            }
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(SqlError::new(
                    "54000",
                    "encoded result exceeds 32 MiB limit",
                ));
            }
            let mut hex = super::bytea::output(bytes, false);
            hex.drain(..2);
            Ok(Value::Text(hex))
        }
        (Function::Overlay, [a, b, Value::Integer(start), rest @ ..]) => {
            if *start <= 0 {
                return Err(SqlError::new(
                    "22011",
                    "negative substring length not allowed",
                ));
            }
            let from = (*start - 1) as usize;
            // A negative length moves the suffix backwards, even into the prefix.
            let suffix = |default: usize| -> Result<usize> {
                let length = match rest {
                    [] => default as i64,
                    [Value::Integer(n)] => *n,
                    _ => return Err(SqlError::new("XX000", "invalid overlay length")),
                };
                let end = start + length;
                if end > i64::from(i32::MAX) {
                    return Err(SqlError::new("22003", "integer out of range"));
                }
                Ok((end - 1).max(0) as usize)
            };
            match (a, b) {
                (Value::Text(text), Value::Text(insert)) => {
                    let to = suffix(insert.chars().count())?;
                    Ok(Value::Text(
                        text.chars()
                            .take(from)
                            .chain(insert.chars())
                            .chain(text.chars().skip(to))
                            .collect(),
                    ))
                }
                (Value::Bytes(bytes), Value::Bytes(insert)) => {
                    let to = suffix(insert.len())?;
                    Ok(Value::Bytes(
                        [
                            &bytes[..from.min(bytes.len())],
                            insert,
                            &bytes[to.min(bytes.len())..],
                        ]
                        .concat(),
                    ))
                }
                _ => Err(SqlError::new("XX000", "invalid overlay operands")),
            }
        }
        (Function::Substr, [value, Value::Integer(start), rest @ ..]) => {
            // SQL start positions below one still consume the missing prefix.
            let from = (*start).max(1);
            let count = match rest {
                [] => usize::MAX,
                [Value::Integer(n)] if *n < 0 => {
                    return Err(SqlError::new(
                        "22011",
                        "negative substring length not allowed",
                    ));
                }
                [Value::Integer(n)] => (*start + *n - from).max(0) as usize,
                _ => return Err(SqlError::new("XX000", "invalid substring length")),
            };
            let skip = (from - 1) as usize;
            match value {
                Value::RawText(b) => super::raw_text::slice(b, skip, count),
                Value::Text(text) => Ok(Value::Text(text.chars().skip(skip).take(count).collect())),
                Value::Bytes(bytes) => Ok(Value::Bytes(
                    bytes.iter().skip(skip).take(count).copied().collect(),
                )),
                _ => Err(SqlError::new("XX000", "invalid substring input")),
            }
        }
        _ => Err(SqlError::new("XX000", "invalid binary string arguments")),
    }
}

fn split_part<'a>(text: &'a str, separator: &str, field: i64) -> Result<&'a str> {
    if field == 0 {
        return Err(SqlError::new("22023", "field position must not be zero"));
    }
    if separator.is_empty() {
        return Ok(if matches!(field, -1 | 1) { text } else { "" });
    }
    // Count from the left even with a negative field number. A reverse
    // search would choose different matches for overlapping separators.
    let mut parts = text.split(separator);
    let index = if field < 0 {
        let Some(index) = parts
            .clone()
            .count()
            .checked_sub(field.unsigned_abs() as usize)
        else {
            return Ok("");
        };
        index
    } else {
        (field - 1) as usize
    };
    Ok(parts.nth(index).unwrap_or(""))
}
