use super::replacement::{Mode, scan};
use crate::sql::{
    array::{self, Array, Dimension, Element},
    functions::Function,
    parser::TableFunction,
    types::*,
};

fn number(args: &[Value], index: usize, name: &str, default: usize) -> Result<usize> {
    let Some(Value::Integer(n)) = args.get(index) else {
        return Ok(default);
    };
    if *n < default as i64 || (name == "endoption" && *n > 1) {
        return Err(SqlError::new(
            "22023",
            format!("invalid value for parameter \"{name}\": {n}"),
        ));
    }
    Ok(*n as usize)
}

// Expanded patterns ignore unescaped whitespace and end-of-line comments
// outside bracket expressions. Preserve a literal initial ']' in a class.
fn expanded(pattern: &str) -> String {
    let mut result = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => {
                chars.by_ref().take_while(|c| *c != '\n').for_each(drop);
            }
            '\\' => {
                result.push(c);
                result.extend(chars.next());
            }
            '[' => {
                result.push(c);
                result.extend(chars.next_if_eq(&'^'));
                result.extend(chars.next_if_eq(&']'));
                for class in chars.by_ref() {
                    result.push(class);
                    if class == ']' {
                        break;
                    }
                }
            }
            c if c.is_ascii_whitespace() => (),
            _ => result.push(c),
        }
    }
    result
}

pub(in crate::sql) fn evaluate(
    function: Function,
    text: &str,
    pattern: &str,
    args: &[Value],
) -> Result<Value> {
    let (name, flags_index) = match function {
        Function::RegexpCount => ("regexp_count", 1),
        Function::RegexpInstr => ("regexp_instr", 3),
        Function::RegexpLike => ("regexp_like", 0),
        Function::RegexpSubstr => ("regexp_substr", 2),
        _ => unreachable!(),
    };
    let start = number(args, 0, "start", 1)?;
    let nth = number(args, 1, "n", 1)?;
    let after = function == Function::RegexpInstr && number(args, 2, "endoption", 0)? == 1;
    let group = number(args, flags_index + 1, "subexpr", 0)?;
    let (mut mode, _, compact) = options(name, pattern, args.get(flags_index))?;
    mode.first_group = group.saturating_sub(1);
    let mut hits = scan::<2>(text, compact.as_deref().unwrap_or(pattern), mode, start - 1)?.hits;
    if function == Function::RegexpCount {
        return Ok(Value::Integer(hits.count() as i64));
    }
    if function == Function::RegexpLike {
        return Ok(Value::Bool(hits.next().is_some()));
    }
    let range = hits.nth(nth - 1).and_then(|(offset, hit)| {
        if group == 0 {
            Some(offset..hit.end as usize - 1)
        } else {
            hit.capture(0)
        }
    });
    if function == Function::RegexpSubstr {
        return Ok(range.map_or(Value::Null, |r| Value::Text(text[r].into())));
    }
    let position = range.map_or(0, |r| {
        let byte = if after { r.end } else { r.start };
        text[..byte].chars().count() as i64 + 1
    });
    Ok(Value::Integer(position))
}

fn options(
    name: &str,
    pattern: &str,
    flags: Option<&Value>,
) -> Result<(Mode, bool, Option<String>)> {
    let mut mode = Mode::default();
    let mut expand = false;
    let mut global = false;
    if let Some(Value::Text(flags)) = flags {
        for flag in flags.chars() {
            match flag {
                'c' | 'i' => mode.insensitive = flag == 'i',
                'm' | 'n' | 's' | 'p' | 'w' => {
                    mode.nl_anchor = matches!(flag, 'm' | 'n' | 'w');
                    mode.nl_stop = matches!(flag, 'm' | 'n' | 'p');
                }
                'x' | 't' => expand = flag == 'x',
                'g' => global = true,
                'b' | 'e' | 'q' => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported regular expression option",
                    ));
                }
                _ => {
                    return Err(SqlError::new(
                        "22023",
                        format!("invalid regular expression option: \"{flag}\""),
                    ));
                }
            }
        }
    }
    if global && name != "regexp_matches" {
        let error = SqlError::new(
            "22023",
            format!("{name}() does not support the \"global\" option"),
        );
        return Err(if name == "regexp_match" {
            error.hint("Use the regexp_matches function instead.")
        } else {
            error
        });
    }
    if pattern.len() > super::MAX_PATTERN {
        return Err(SqlError::new(
            "54000",
            "regular expression pattern limit exceeded",
        ));
    }
    let compact = expand.then(|| expanded(pattern));
    Ok((mode, global, compact))
}

fn capacity() -> SqlError {
    SqlError::new(
        "54000",
        "regular expression result exceeds supported limits",
    )
}

fn array(values: Vec<Value>) -> Result<Value> {
    let result = Array {
        dimensions: vec![Dimension {
            lower: 1,
            length: values.len(),
        }],
        element: Element::Text,
        values,
    };
    if !array::valid(&result, Element::Text) {
        return Err(capacity());
    }
    Ok(Value::Array(Box::new(result)))
}

const MAX_RESULTS: usize = 10_000;

fn captures(name: &str, args: &[Value]) -> Result<Vec<Value>> {
    let [Value::Text(text), Value::Text(pattern), ..] = args else {
        return Err(SqlError::new("XX000", "invalid regexp match input"));
    };
    let (mode, global, compact) = options(name, pattern, args.get(2))?;
    // Two byte offsets per capture. A bounded number of slots keeps
    // memory proportional to the input even for deeply nested patterns.
    const GROUPS: usize = 12;
    let scan = scan::<{ 2 * GROUPS }>(text, compact.as_deref().unwrap_or(pattern), mode, 0)?;
    if scan.groups > GROUPS {
        return Err(capacity());
    }
    let mut rows = Vec::new();
    for (start, hit) in scan.hits {
        if rows.len() == MAX_RESULTS {
            return Err(capacity());
        }
        let values = if scan.groups == 0 {
            vec![Value::Text(text[start..hit.end as usize - 1].into())]
        } else {
            (0..scan.groups)
                .map(|n| {
                    hit.capture(n)
                        .map_or(Value::Null, |range| Value::Text(text[range].into()))
                })
                .collect()
        };
        rows.push(array(values)?);
        if !global {
            break;
        }
    }
    Ok(rows)
}

fn split(name: &str, args: &[Value]) -> Result<Vec<Value>> {
    let [Value::Text(text), Value::Text(pattern), ..] = args else {
        return Err(SqlError::new("XX000", "invalid regexp split input"));
    };
    let (mode, _, compact) = options(name, pattern, args.get(2))?;
    let scan = scan::<0>(text, compact.as_deref().unwrap_or(pattern), mode, 0)?;
    let mut pieces = Vec::new();
    let mut previous = 0;
    for (start, hit) in scan.hits {
        let end = hit.end as usize - 1;
        // Ignore zero-width separators at either edge or immediately
        // after another separator. Consuming separators may yield empty fields.
        if start == end && (start == previous || start == text.len()) {
            continue;
        }
        if pieces.len() + 1 >= MAX_RESULTS {
            return Err(capacity());
        }
        pieces.push(Value::Text(text[previous..start].into()));
        previous = end;
    }
    pieces.push(Value::Text(text[previous..].into()));
    Ok(pieces)
}

pub(in crate::sql) fn scalar(function: Function, args: &[Value]) -> Result<Value> {
    match function {
        Function::RegexpMatch => Ok(captures("regexp_match", args)?.pop().unwrap_or(Value::Null)),
        Function::RegexpSplitToArray => array(split("regexp_split_to_array", args)?),
        _ => unreachable!(),
    }
}

pub(in crate::sql) fn rows(function: &TableFunction, args: &[Value]) -> Result<Vec<Value>> {
    if args.contains(&Value::Null) {
        return Ok(Vec::new());
    }
    match function {
        TableFunction::RegexpMatches => captures("regexp_matches", args),
        TableFunction::RegexpSplitToTable => split("regexp_split_to_table", args),
        _ => unreachable!(),
    }
}
