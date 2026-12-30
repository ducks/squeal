//! SQL regular expression predicates and three-argument substring.
use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::{BindingContext, Result, SqlError, Type, Value},
};
use regex::{Regex, RegexBuilder};

pub(super) fn bind(args: Vec<Bound>, ty: Type, context: BindingContext) -> Result<Bound> {
    let args = args
        .into_iter()
        .map(|a| {
            if !matches!(
                a.ty.string_cast_type(),
                Type::Text | Type::Name | Type::Unknown
            ) {
                return Err(SqlError::new("42883", "SQL pattern arguments must be text"));
            }
            coerce_with_context(a, Type::Text, context)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Similar(args),
        ty,
        label: if ty == Type::Bool {
            "?column?"
        } else {
            "substring"
        }
        .into(),
    })
}

fn limit() -> SqlError {
    SqlError::new("54000", "regular expression match work limit exceeded")
}

// Keep each section separate. Alternation binds inside a section and a
// quoted double quote inside a bracket expression is a literal.
fn parts(sql: &str, escape: &str) -> Result<Vec<String>> {
    if sql.len() > 4096 {
        return Err(limit());
    }
    let mut escapes = escape.chars();
    let escape = escapes.next();
    if escapes.next().is_some() {
        return Err(SqlError::new("22025", "invalid escape string")
            .hint("Escape string must be empty or one character."));
    }
    let mut sections = Vec::new();
    let mut part = String::new();
    let mut depth = 0;
    let mut class_pos = 0;
    let mut chars = sql.chars();
    while let Some(ch) = chars.next() {
        if Some(ch) == escape {
            let Some(next) = chars.next() else { break };
            if next == '"' && depth == 0 {
                if sections.len() == 2 {
                    return Err(SqlError::new(
                        "2200C",
                        "SQL regular expression may not contain more than two escape-double-quote separators",
                    ));
                }
                sections.push(std::mem::take(&mut part));
            } else {
                part.push('\\');
                part.push(next);
                class_pos = 3;
            }
        } else if depth > 0 {
            match ch {
                ']' if class_pos >= 3 => depth -= 1,
                '[' => {
                    depth += 1;
                    class_pos = 3;
                }
                '^' => class_pos += 1,
                _ => class_pos = 3,
            }
            if ch == '\\' {
                part.push('\\');
            }
            part.push(ch);
        } else {
            match ch {
                '[' => {
                    depth = 1;
                    class_pos = 1;
                    part.push(ch);
                }
                '%' => part.push_str(".*"),
                '_' => part.push('.'),
                '(' => part.push_str("(?:"),
                '.' | '^' | '$' | '\\' => {
                    part.push('\\');
                    part.push(ch);
                }
                _ => part.push(ch),
            }
        }
    }
    sections.push(part);
    Ok(sections)
}

fn anchored(parts: &[String]) -> String {
    let mut result = format!("^(?:{}", parts[0]);
    if let Some(middle) = parts.get(1) {
        result.push_str("){1,1}?(");
        result.push_str(middle);
    }
    if let Some(last) = parts.get(2) {
        result.push_str("){1,1}(?:");
        result.push_str(last);
    }
    result.push_str(")$");
    result
}

pub(super) fn pattern(sql: &str, escape: &str) -> Result<String> {
    Ok(anchored(&parts(sql, escape)?))
}

fn compile(source: &str) -> Result<Regex> {
    RegexBuilder::new(source)
        .dot_matches_new_line(true)
        .size_limit(1024 * 1024)
        .dfa_size_limit(1024 * 1024)
        .build()
        .map_err(|error| {
            if matches!(error, regex::Error::CompiledTooBig(_)) {
                return limit();
            }
            let message = error.to_string();
            let reason = if message.contains("unclosed group") || message.contains("unopened group")
            {
                "parentheses () not balanced"
            } else if message.contains("unclosed character class") {
                "brackets [] not balanced"
            } else if message.contains("invalid character class range") {
                "invalid character range"
            } else if message.contains("repetition operator missing") {
                "quantifier operand invalid"
            } else {
                return SqlError::new("0A000", "unsupported SQL regular expression syntax");
            };
            SqlError::new("2201B", format!("invalid regular expression: {reason}"))
        })
}

fn run(ty: Type, text: &str, sql: &str, escape: &str) -> Result<Value> {
    let parts = parts(sql, escape)?;
    let mut budget = 4 * 1024 * 1024usize;
    let mut check = |re: &Regex, s: &str| -> Result<bool> {
        let cost = (s.len() + 1).saturating_mul(re.as_str().len() + 1);
        budget = budget.checked_sub(cost).ok_or_else(limit)?;
        Ok(re.is_match(s))
    };
    if ty == Type::Bool || parts.len() == 1 {
        let matched = check(&compile(&anchored(&parts))?, text)?;
        return Ok(if ty == Type::Bool {
            Value::Bool(matched)
        } else if matched {
            Value::Text(text.into())
        } else {
            Value::Null
        });
    }
    // A leftmost-first engine cannot choose the shortest prefix and longest
    // capture across alternatives. Check UTF-8 boundaries in SQL priority order.
    let first = compile(&format!("^(?:{})$", parts[0]))?;
    let middle = compile(&format!("^(?:{})$", parts[1]))?;
    let last = compile(&format!(
        "^(?:{})$",
        parts.get(2).map_or("", String::as_str)
    ))?;
    let boundaries = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain([text.len()]);
    for start in boundaries.clone() {
        if !check(&first, &text[..start])? {
            continue;
        }
        for end in boundaries.clone().rev().take_while(|&end| end >= start) {
            if check(&last, &text[end..])? && check(&middle, &text[start..end])? {
                return Ok(Value::Text(text[start..end].into()));
            }
        }
    }
    Ok(Value::Null)
}

pub(super) fn evaluate(ty: Type, args: &[Value]) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let [Value::Text(text), Value::Text(sql), Value::Text(escape)] = args else {
        return Err(SqlError::new("XX000", "invalid SQL pattern arguments"));
    };
    run(ty, text, sql, escape).map_err(|mut error| {
        if ty == Type::Text {
            error.context = Some(r#"SQL function "substring" statement 1"#.into());
        }
        error
    })
}
