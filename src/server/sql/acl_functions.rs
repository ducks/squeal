use super::{
    bind::{self, Bound, Kind},
    types::*,
};

pub(super) fn bind_call(name: &str, args: Vec<Bound>) -> Result<Bound> {
    let fill = name == "array_fill";
    let expected: &[Type] = if fill {
        &[Type::AclItem, Type::Array(super::array::Element::Int4)]
    } else {
        &[Type::Oid, Type::Oid, Type::Text, Type::Bool]
    };
    if expected.len() != args.len() {
        return Err(SqlError::new(
            "42883",
            format!("unsupported {name} signature"),
        ));
    }
    let args = args
        .into_iter()
        .zip(expected)
        .map(|(arg, &ty)| {
            if ty == Type::Oid && arg.ty == Type::Int4 {
                bind::coerce_mode(arg, ty, true)
            } else {
                bind::coerce(arg, ty)
            }
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        ty: if fill { Type::AclArray } else { Type::AclItem },
        label: name.into(),
        kind: Kind::AclCall(fill, args),
    })
}

fn role(id: i64, ctx: EvaluationContext) -> Result<String> {
    if id == 0 {
        return Ok(String::new());
    }
    let name = ctx
        .relations
        .and_then(|r| r.role_oids.iter().find(|(_, oid)| i64::from(**oid) == id))
        .map_or_else(|| id.to_string(), |(name, _)| name.clone());
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(SqlError::new("0A000", "quoted ACL roles are unsupported"));
    }
    Ok(name)
}

pub(super) fn evaluate(
    fill: bool,
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    let values = args
        .iter()
        .map(|a| bind::evaluate(a, row, params, ctx))
        .collect::<Result<Vec<_>>>()?;
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    if fill {
        let [Value::Text(item), Value::Array(dims)] = values.as_slice() else {
            return Err(SqlError::new("42804", "invalid ACL array input"));
        };
        let [Value::Integer(n)] = dims.values.as_slice() else {
            return Err(SqlError::new(
                "0A000",
                "only one-dimensional ACL arrays are supported",
            ));
        };
        let n = usize::try_from(*n)
            .map_err(|_| SqlError::new("2202E", "array size exceeds the maximum allowed"))?;
        let size = n
            .checked_mul(item.len() + 1)
            .filter(|&s| s <= 16 * 1024 * 1024)
            .ok_or_else(|| SqlError::new("54000", "ACL array too large"))?;
        let mut text = String::with_capacity(size + 2);
        text.push('{');
        for i in 0..n {
            if i > 0 {
                text.push(',');
            }
            text.push_str(item);
        }
        text.push('}');
        return Ok(Value::Text(text));
    }
    let [
        Value::Integer(grantee),
        Value::Integer(grantor),
        Value::Text(right),
        Value::Bool(option),
    ] = values.as_slice()
    else {
        return Err(SqlError::new("42804", "invalid ACL item input"));
    };
    let mode = match right.to_ascii_uppercase().as_str() {
        "INSERT" => "a",
        "SELECT" => "r",
        "UPDATE" => "w",
        "DELETE" => "d",
        "TRUNCATE" => "D",
        "REFERENCES" => "x",
        "TRIGGER" => "t",
        "EXECUTE" => "X",
        "USAGE" => "U",
        "CREATE" => "C",
        "TEMP" | "TEMPORARY" => "T",
        "CONNECT" => "c",
        "SET" => "s",
        "ALTER SYSTEM" => "A",
        "MAINTAIN" => "m",
        _ => {
            return Err(SqlError::new(
                "22023",
                format!("unrecognized privilege type: \"{right}\""),
            ));
        }
    };
    Ok(Value::Text(format!(
        "{}={mode}{}/{}",
        role(*grantee, ctx)?,
        if *option { "*" } else { "" },
        role(*grantor, ctx)?
    )))
}

// PostgreSQL acl.h order. A star attaches grant option to the preceding right.
const RIGHTS: &str = "arwdDxtXUCTcsAm";

fn normalize(text: &str) -> Result<String> {
    let mut rights = [0; RIGHTS.len()];
    let mut last: Option<usize> = None;
    for flag in text.bytes() {
        if flag == b'*' {
            if let Some(i) = last {
                rights[i] = 2;
            }
            continue;
        }
        let i = RIGHTS.bytes().position(|b| b == flag).ok_or_else(|| {
            SqlError::new(
                "22P02",
                format!("invalid mode character: must be one of \"{RIGHTS}\""),
            )
        })?;
        rights[i] = rights[i].max(1);
        last = Some(i);
    }
    let mut result = String::new();
    for (flag, n) in RIGHTS.chars().zip(rights) {
        if n > 0 {
            result.push(flag);
        }
        if n == 2 {
            result.push('*');
        }
    }
    Ok(result)
}

fn plain(name: &str) -> bool {
    name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn valid_item(item: &str) -> bool {
    let Some((name, rest)) = item.split_once('=') else {
        return false;
    };
    let Some((flags, grantor)) = rest.split_once('/') else {
        return false;
    };
    plain(name)
        && !grantor.is_empty()
        && plain(grantor)
        && normalize(flags).is_ok_and(|v| v == flags)
}

pub(super) fn input(text: &str, ctx: EvaluationContext) -> Result<Value> {
    let (grantee, rest) = text
        .trim()
        .split_once('=')
        .ok_or_else(|| SqlError::new("22P02", "missing \"=\" sign"))?;
    let (flags, grantor) = rest
        .split_once('/')
        .ok_or_else(|| SqlError::new("0A000", "implicit ACL grantor is unsupported"))?;
    if grantor.is_empty() {
        return Err(SqlError::new("22P02", "a name must follow the \"/\" sign"));
    }
    let flags = normalize(flags)?;
    for name in [grantee, grantor] {
        if !plain(name) {
            return Err(SqlError::new("0A000", "quoted ACL roles are unsupported"));
        }
        if !name.is_empty()
            && !ctx
                .relations
                .is_some_and(|r| r.role_oids.contains_key(name))
        {
            return Err(SqlError::new(
                "42704",
                format!("role \"{name}\" does not exist"),
            ));
        }
    }
    Ok(Value::Text(format!("{grantee}={flags}/{grantor}")))
}
