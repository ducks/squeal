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
