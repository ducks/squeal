use super::{
    array::{Array, Dimension, Element},
    bind::{Bound, Kind, coerce},
    functions::Function,
    types::*,
};

pub(super) mod formatting;
mod timestamp_format;
pub(super) use timestamp_format::input::parse as parse_datetime;

const MAX_BYTES: usize = 1024 * 1024;

fn limit() -> SqlError {
    SqlError::new("54000", "identifier or text result exceeds limit")
}

fn parse(input: &str, strict: bool) -> Result<Value> {
    let invalid = || {
        SqlError::new(
            "22023",
            format!("string is not a valid identifier: \"{input}\""),
        )
    };
    let start = |c: char| c == '_' || c.is_ascii_alphabetic() || !c.is_ascii();
    let space = |c: &char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c');
    if input.len() > MAX_BYTES {
        return Err(limit());
    }
    let mut chars = input.chars().peekable();
    let mut values = Vec::new();
    loop {
        while chars.next_if(space).is_some() {}
        if values.len() == 10_000 {
            return Err(limit());
        }
        let mut name = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next() {
                    Some('"') if chars.next_if_eq(&'"').is_none() => break,
                    Some(c) => name.push(c),
                    None => return Err(invalid().detail("String has unclosed double quotes.")),
                }
            }
            if name.is_empty() {
                return Err(invalid().detail("Quoted identifier must not be empty."));
            }
        } else if chars.peek().is_some_and(|&c| start(c)) {
            while let Some(c) = chars.next_if(|&c| start(c) || c == '$' || c.is_ascii_digit()) {
                name.push(c.to_ascii_lowercase());
            }
        } else if chars.peek() == Some(&'.') {
            return Err(invalid().detail("No valid identifier before \".\"."));
        } else if !values.is_empty() {
            return Err(invalid().detail("No valid identifier after \".\"."));
        } else {
            return Err(invalid());
        }
        values.push(Value::Text(name));
        while chars.next_if(space).is_some() {}
        if chars.next_if_eq(&'.').is_none() {
            if strict && chars.peek().is_some() {
                return Err(invalid());
            }
            break;
        }
    }
    Ok(Value::Array(Box::new(Array {
        element: Element::Text,
        dimensions: vec![Dimension {
            lower: 1,
            length: values.len(),
        }],
        values,
    })))
}

pub(super) fn bind(
    function: Function,
    name: &str,
    mut args: Vec<Bound>,
    position: usize,
    last_position: usize,
) -> Result<Bound> {
    let variadic = name.starts_with("\0variadic.");
    let name = name.strip_prefix("\0variadic.").unwrap_or(name);
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    if variadic {
        let expected = if function == Function::Concat { 1 } else { 2 };
        if args.len() != expected {
            return Err(invalid());
        }
        if !matches!(args[expected - 1].ty, Type::Array(_)) {
            return Err(
                SqlError::new("42804", "VARIADIC argument must be an array").at(last_position)
            );
        }
    }
    let result = match (function, args.len()) {
        (Function::ArrayLength | Function::ArrayLower | Function::ArrayUpper, 2) => Type::Int4,
        (Function::ArrayDims, 1) => Type::Text,
        (Function::Cardinality, 1) => Type::Int4,
        (Function::AmValidate, 1) => Type::Bool,
        (Function::UserById, 1) => Type::Name,
        (Function::ArrayToString, 2 | 3) => Type::Text,
        (Function::Reverse, 1) if args[0].ty == Type::Bytea => Type::Bytea,
        (Function::BothTrim | Function::LeftTrim | Function::RightTrim, 1..=2) => {
            if args.len() == 2 && args.iter().any(|a| a.ty == Type::Bytea) {
                Type::Bytea
            } else {
                Type::Text
            }
        }
        (Function::Reverse | Function::QuoteLiteral | Function::QuoteIdent, 1)
        | (Function::TextRight, 2)
        | (Function::Concat, 1..=100)
        | (Function::ConcatWs, 2..=100) => Type::Text,
        (Function::ToDate, 2) => Type::Date,
        (Function::RowToJson, 1) => Type::Json,
        (Function::ToNumber, 2) => Type::Numeric,
        (Function::ParseIdent, 1 | 2) => Type::Array(Element::Text),
        (Function::DescribeObject, 3)
        | (Function::ToChar, 2)
        | (Function::Repeat, 2)
        | (Function::Format, 1..=100) => Type::Text,
        _ => return Err(invalid()),
    };
    for (i, arg) in args.iter_mut().enumerate() {
        let target = match (function, i) {
            (
                Function::Reverse | Function::BothTrim | Function::LeftTrim | Function::RightTrim,
                _,
            ) => result,
            (Function::RowToJson, 0) => {
                if matches!(arg.ty, Type::Composite(_) | Type::Record)
                    || matches!(arg.kind, Kind::Literal(Value::Null))
                {
                    continue;
                }
                return Err(invalid());
            }
            (Function::ToChar, 0)
                if matches!(
                    arg.ty.numeric_base(),
                    Type::Date
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                        | Type::Scalar(super::discovery::Kind::Interval)
                        | Type::Int8
                        | Type::Numeric
                        | Type::Float4
                        | Type::Float8
                ) =>
            {
                arg.ty
            }
            (Function::AmValidate | Function::UserById, 0)
                if matches!(
                    arg.ty,
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Registered(crate::sql::reg_alias::Alias::Role)
                ) =>
            {
                *arg = coerce(arg.clone(), Type::Oid)?;
                continue;
            }
            (Function::AmValidate | Function::UserById, 0) => Type::Oid,
            (
                Function::ArrayLength
                | Function::ArrayLower
                | Function::ArrayUpper
                | Function::ArrayDims
                | Function::Cardinality
                | Function::ArrayToString,
                0,
            ) if matches!(arg.ty, Type::Array(_) | Type::AclArray) => {
                continue;
            }
            (
                Function::ArrayLength
                | Function::ArrayLower
                | Function::ArrayUpper
                | Function::ArrayDims
                | Function::Cardinality,
                0,
            ) if super::discovery::vector_element(arg.ty).is_some() => {
                continue;
            }
            (
                Function::ArrayLength
                | Function::ArrayLower
                | Function::ArrayUpper
                | Function::ArrayDims
                | Function::Cardinality,
                0,
            ) => return Err(invalid()),
            (Function::ArrayLength | Function::ArrayLower | Function::ArrayUpper, 1) => Type::Int4,
            (Function::ArrayToString, 0) => return Err(invalid()),
            (Function::ArrayToString, _) => Type::Text,
            (Function::ToChar, 0) if arg.ty != Type::Unknown => Type::Int4,
            (Function::ToChar, 0) => return Err(invalid()),
            (Function::ToChar | Function::ToDate | Function::ToNumber, 1) => Type::Text,
            (Function::Concat | Function::QuoteLiteral, 0) if arg.ty != Type::Unknown => continue,
            (Function::TextRight, 1) => Type::Int4,
            (Function::DescribeObject, 0 | 1) => Type::Oid,
            (_, 0) => Type::Text,
            (Function::ParseIdent, 1) => Type::Bool,
            (Function::DescribeObject, 2) | (Function::Repeat, 1) => Type::Int4,
            _ if arg.ty != Type::Unknown => continue,
            _ => Type::Text,
        };
        if !(arg.ty == target
            || arg.ty == Type::Unknown
            || (target == Type::Oid && arg.ty == Type::Regclass)
            || (target == Type::Text && matches!(arg.ty, Type::Name | Type::Varchar(_)))
            || (target == Type::Int4 && arg.ty == Type::Int2))
        {
            return Err(invalid());
        }
        *arg = coerce(arg.clone(), target)?;
    }
    Ok(Bound {
        kind: Kind::Identifier(function, args, variadic),
        ty: result,
        label: name.into(),
    })
}

fn dimensions(function: Function, dims: &[Dimension], rest: &[Value]) -> Result<Value> {
    let upper = |d: &Dimension| i64::from(d.lower) + d.length as i64 - 1;
    if function == Function::Cardinality {
        return Ok(Value::Integer(if dims.is_empty() {
            0
        } else {
            dims.iter().map(|d| d.length as i64).product()
        }));
    }
    if function == Function::ArrayDims {
        if dims.is_empty() {
            return Ok(Value::Null);
        }
        return Ok(Value::Text(
            dims.iter()
                .map(|d| format!("[{}:{}]", d.lower, upper(d)))
                .collect(),
        ));
    }
    let [Value::Integer(n)] = rest else {
        return Ok(Value::Null);
    };
    let Some(d) = usize::try_from(*n)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| dims.get(i))
    else {
        return Ok(Value::Null);
    };
    Ok(Value::Integer(match function {
        Function::ArrayLength => d.length as i64,
        Function::ArrayLower => i64::from(d.lower),
        Function::ArrayUpper => upper(d),
        _ => unreachable!(),
    }))
}

pub(super) fn evaluate(
    function: Function,
    values: &[Value],
    input_type: Option<Type>,
    variadic: bool,
    context: EvaluationContext,
) -> Result<Value> {
    if matches!(
        function,
        Function::ArrayLength
            | Function::ArrayLower
            | Function::ArrayUpper
            | Function::ArrayDims
            | Function::Cardinality
            | Function::ArrayToString
    ) && input_type == Some(Type::AclArray)
    {
        if let Some((Value::Text(text), rest)) = values.split_first() {
            let array = super::array::input(text, Element::Text, false, context)?;
            let mut args = vec![Value::Array(Box::new(array))];
            args.extend_from_slice(rest);
            return evaluate(
                function,
                &args,
                Some(Type::Array(Element::Text)),
                variadic,
                context,
            );
        }
    }
    match (function, values) {
        (Function::Random | Function::RandomNormal | Function::SetSeed, _) => {
            super::random_call::evaluate(function, values, context)
        }
        (Function::AmValidate, [Value::Integer(id)]) => context
            .enums
            .and_then(|r| r.scalar_gin.as_ref())
            .and_then(|g| g.validate_class(*id as u32))
            .or_else(|| {
                context
                    .relations?
                    .hash_class_validity
                    .get(&(*id as u32))
                    .copied()
            })
            .or_else(|| super::engine::class_validation::validate(*id as u32))
            .map(Value::Bool)
            .ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "operator class validation is unsupported for this class",
                )
            }),
        (Function::UserById, [Value::Integer(id)]) => {
            let name = context
                .relations
                .and_then(|names| {
                    names
                        .role_oids
                        .iter()
                        .find(|(_, oid)| i64::from(**oid) == *id)
                })
                .map_or_else(|| format!("unknown (OID={id})"), |(n, _)| n.clone());
            Ok(Value::Text(name))
        }
        (
            Function::ArrayLength
            | Function::ArrayLower
            | Function::ArrayUpper
            | Function::ArrayDims
            | Function::Cardinality,
            [Value::Scalar(kind, text), rest @ ..],
        ) if super::discovery::vector_element(Type::Scalar(*kind)).is_some() => dimensions(
            function,
            &[Dimension {
                lower: 0,
                length: text.split_ascii_whitespace().count(),
            }],
            rest,
        ),
        (
            Function::ArrayLength
            | Function::ArrayLower
            | Function::ArrayUpper
            | Function::ArrayDims
            | Function::Cardinality,
            [Value::Array(array), rest @ ..],
        ) => dimensions(function, &array.dimensions, rest),
        (Function::ArrayToString, [Value::Array(array), Value::Text(delimiter), rest @ ..]) => {
            let null = match rest {
                [Value::Text(v)] => Some(v.as_str()),
                _ => None,
            };
            let mut result = String::new();
            let mut first = true;
            for value in &array.values {
                let text = value.wire_with_context(context);
                let Some(part) = text.as_deref().or(null) else {
                    continue;
                };
                if result.len() + part.len() + if first { 0 } else { delimiter.len() } > MAX_BYTES {
                    return Err(limit());
                }
                if !first {
                    result.push_str(delimiter);
                }
                result.push_str(part);
                first = false;
            }
            Ok(Value::Text(result))
        }
        (Function::Format | Function::Concat | Function::ConcatWs, _) => {
            let (head, args) = if function == Function::Concat {
                ("", values)
            } else {
                match values.split_first() {
                    Some((Value::Null, _)) => return Ok(Value::Null),
                    Some((Value::Text(head), rest)) => (head.as_str(), rest),
                    _ => return Err(SqlError::new("XX000", "invalid string function arguments")),
                }
            };
            let args = if variadic {
                match args {
                    [Value::Array(array)] => array.values.as_slice(),
                    [Value::Null] if function == Function::Format => &[],
                    [Value::Null] => return Ok(Value::Null),
                    _ => return Err(SqlError::new("XX000", "invalid variadic arguments")),
                }
            } else {
                args
            };
            if function == Function::Format {
                return formatting::render(head, args, context).map(Value::Text);
            }
            let mut out = String::new();
            for (i, text) in args
                .iter()
                .filter_map(|a| a.wire_with_context(context))
                .enumerate()
            {
                if i > 0 {
                    out.push_str(head);
                }
                out.push_str(&text);
                if out.len() > MAX_BYTES {
                    return Err(limit());
                }
            }
            Ok(Value::Text(out))
        }
        (_, args) if args.contains(&Value::Null) => Ok(Value::Null),
        (Function::Reverse, [Value::RawText(b)]) => super::raw_text::reverse(b),
        (Function::Reverse, [Value::Bytes(bytes)]) => {
            Ok(Value::Bytes(bytes.iter().rev().copied().collect()))
        }
        (
            Function::BothTrim | Function::LeftTrim | Function::RightTrim,
            [Value::Text(text), rest @ ..],
        ) => {
            let set = match rest {
                [] => " ",
                [Value::Text(set)] => set.as_str(),
                _ => return Err(SqlError::new("XX000", "invalid trim characters")),
            };
            // A bit per Unicode scalar keeps membership checks bounded even
            // when the trim set repeats a character many times.
            let mut bits = Vec::<u64>::new();
            for ch in set.chars() {
                let code = ch as usize;
                if bits.len() <= code / 64 {
                    bits.resize(code / 64 + 1, 0);
                }
                bits[code / 64] |= 1 << (code % 64);
            }
            let member = |ch: char| {
                let code = ch as usize;
                bits.get(code / 64)
                    .is_some_and(|word| word & (1 << (code % 64)) != 0)
            };
            let text = if function != Function::RightTrim {
                text.trim_start_matches(member)
            } else {
                text
            };
            let text = if function != Function::LeftTrim {
                text.trim_end_matches(member)
            } else {
                text
            };
            Ok(Value::Text(text.into()))
        }
        (
            Function::BothTrim | Function::LeftTrim | Function::RightTrim,
            [Value::Bytes(bytes), Value::Bytes(set)],
        ) => {
            let mut member = [false; 256];
            for &byte in set {
                member[byte as usize] = true;
            }
            let mut start = 0;
            let mut end = bytes.len();
            if function != Function::RightTrim {
                while start < end && member[bytes[start] as usize] {
                    start += 1;
                }
            }
            if function != Function::LeftTrim {
                while end > start && member[bytes[end - 1] as usize] {
                    end -= 1;
                }
            }
            Ok(Value::Bytes(bytes[start..end].to_vec()))
        }
        (Function::Reverse, [Value::Text(text)]) => Ok(Value::Text(text.chars().rev().collect())),
        (Function::TextRight, [Value::Text(text), Value::Integer(count)]) => {
            let n = count.unsigned_abs() as usize;
            let start = if *count >= 0 {
                text.chars().count().saturating_sub(n)
            } else {
                n
            };
            Ok(Value::Text(text.chars().skip(start).collect()))
        }
        (Function::ToDate, [Value::Text(input), Value::Text(mask)]) => {
            parse_datetime(input, mask, context, true)
        }
        (Function::QuoteIdent, [Value::Text(name)]) => {
            Ok(Value::Text(super::regclass::quote(name)))
        }
        (Function::QuoteLiteral, [value]) => Ok(Value::Text(formatting::literal(
            &value
                .wire_with_context(context)
                .ok_or_else(|| SqlError::new("XX000", "invalid literal"))?,
        ))),
        (
            Function::DescribeObject,
            [
                Value::Integer(class),
                Value::Integer(obj),
                Value::Integer(sub),
            ],
        ) => super::base::describe(*class, *obj, *sub, context),
        (Function::RowToJson, [Value::Record(record)]) => {
            super::json::row(record, input_type, context)
        }
        (Function::ParseIdent, [Value::Text(input)]) => parse(input, true),
        (Function::ParseIdent, [Value::Text(input), Value::Bool(strict)]) => parse(input, *strict),
        (Function::ToChar, [Value::Timestamp(d), Value::Text(mask)]) => {
            timestamp_format::timestamp(*d, mask, None)
        }
        (Function::ToChar, [Value::Timestamptz(d), Value::Text(mask)]) => {
            timestamp_format::timestamp(*d, mask, Some(context.timezone))
        }
        (
            Function::ToChar,
            [
                Value::Scalar(super::discovery::Kind::Interval, text),
                Value::Text(mask),
            ],
        ) => timestamp_format::interval(text, mask),
        (Function::ToChar, [Value::Date(d), Value::Text(mask)]) => {
            super::date::month_name(*d, mask)
        }
        (Function::ToNumber, [Value::Text(input), Value::Text(mask)]) => {
            super::number_format::parse(input, mask)
        }
        (Function::ToChar, [n, Value::Text(mask)]) => {
            super::number_format::format(n, mask, input_type == Some(Type::Int8)).map(Value::Text)
        }
        (Function::Repeat, [Value::Text(text), Value::Integer(count)]) => {
            let count = (*count).max(0) as usize;
            if text.len().saturating_mul(count) > MAX_BYTES {
                return Err(limit());
            }
            Ok(Value::Text(text.repeat(count)))
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid identifier function operands",
        )),
    }
}

pub(super) fn concat(left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (_, Value::Null) | (Value::Null, _) => Ok(Value::Null),
        (a @ Value::RawText(_), b) | (a, b @ Value::RawText(_)) => {
            let a = super::raw_text::bytes(&a)?;
            let b = super::raw_text::bytes(&b)?;
            if a.len() + b.len() > MAX_BYTES {
                return Err(limit());
            }
            Ok(super::raw_text::datum([a, b].concat()))
        }
        (Value::Text(mut a), Value::Text(b)) => {
            if a.len() + b.len() > MAX_BYTES {
                return Err(limit());
            }
            a.push_str(&b);
            Ok(Value::Text(a))
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid text concatenation operands",
        )),
    }
}
