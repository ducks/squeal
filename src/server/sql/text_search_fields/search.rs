use super::replacement::{Mode, scan};
use crate::sql::{functions::Function, types::*};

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
    let mut mode = Mode {
        first_group: group.saturating_sub(1),
        ..Default::default()
    };
    let mut expand = false;
    let mut global = false;
    if let Some(Value::Text(flags)) = args.get(flags_index) {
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
    if global {
        return Err(SqlError::new(
            "22023",
            format!("{name}() does not support the \"global\" option"),
        ));
    }
    if pattern.len() > super::MAX_PATTERN {
        return Err(SqlError::new(
            "54000",
            "regular expression pattern limit exceeded",
        ));
    }
    let compact = expand.then(|| expanded(pattern));
    let mut hits = scan::<2>(text, compact.as_deref().unwrap_or(pattern), mode, start - 1)?;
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
