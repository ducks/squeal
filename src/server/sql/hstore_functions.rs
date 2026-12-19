use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Compare,
    Input,
    Output,
    Send,
    Fetch,
    Exists,
    Defined,
    Contains,
    Concat,
    Delete,
    Construct,
}
impl Operation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Compare => "hstore_cmp",
            Self::Input => "hstore_in",
            Self::Output => "hstore_out",
            Self::Send => "hstore_send",
            Self::Fetch => "fetchval",
            Self::Exists => "exist",
            Self::Defined => "defined",
            Self::Contains => "hs_contains",
            Self::Concat => "hs_concat",
            Self::Delete => "delete",
            Self::Construct => "hstore",
        }
    }
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "hstore_cmp" => Self::Compare,
            "hstore_in" => Self::Input,
            "hstore_out" => Self::Output,
            "hstore_send" => Self::Send,
            "fetchval" => Self::Fetch,
            "exist" => Self::Exists,
            "defined" => Self::Defined,
            "hs_contains" => Self::Contains,
            "hs_concat" => Self::Concat,
            "delete" => Self::Delete,
            "hstore" => Self::Construct,
            _ => return None,
        })
    }
}

pub fn bind(name: &str, args: Vec<Bound>, context: BindingContext) -> Result<Bound> {
    let (schema, local) = name
        .split_once('.')
        .map_or((None, name), |(s, n)| (Some(s), n));
    let missing = || {
        SqlError::new(
            "42883",
            format!("function {name} does not exist for these argument types"),
        )
    };
    let op = Operation::named(local).ok_or_else(missing)?;
    let installation = context
        .enums
        .and_then(|r| r.hstore.as_ref())
        .filter(|_| context.search_path.public_visible(schema))
        .ok_or_else(missing)?;
    let ty = Type::Hstore(installation.type_oid);
    let (targets, output) = match op {
        Operation::Compare => (vec![ty, ty], Type::Int4),
        Operation::Input => (vec![Type::Cstring], ty),
        Operation::Output => (vec![ty], Type::Cstring),
        Operation::Send => (vec![ty], Type::Bytea),
        Operation::Fetch => (vec![ty, Type::Text], Type::Text),
        Operation::Exists | Operation::Defined => (vec![ty, Type::Text], Type::Bool),
        Operation::Contains => (vec![ty, ty], Type::Bool),
        Operation::Concat => (vec![ty, ty], ty),
        Operation::Delete => (vec![ty, Type::Text], ty),
        Operation::Construct => (vec![Type::Text, Type::Text], ty),
    };
    if args.len() != targets.len() {
        return Err(missing());
    }
    if op == Operation::Delete && args.get(1).is_some_and(|arg| arg.ty == Type::Unknown) {
        return Err(SqlError::new(
            "0A000",
            "delete with an unknown argument requires unsupported hstore overload resolution",
        ));
    }
    let mut coerced = Vec::new();
    for (arg, target) in args.into_iter().zip(targets) {
        if arg.ty != Type::Unknown
            && arg.ty != target
            && !(target == Type::Text && matches!(arg.ty, Type::Varchar(_) | Type::Name))
        {
            return Err(missing());
        }
        coerced.push(coerce_with_context(arg, target, context)?);
    }
    Ok(Bound {
        ty: output,
        label: local.into(),
        kind: Kind::HstoreCall(
            op,
            installation.type_oid,
            installation.functions[op.name()],
            coerced,
        ),
    })
}

pub fn evaluate(
    op: Operation,
    oid: u32,
    function_oid: u32,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let installed = context.enums.and_then(|r| r.hstore.as_ref());
    if !installed
        .is_some_and(|h| h.type_oid == oid && h.functions.get(op.name()) == Some(&function_oid))
    {
        return Err(SqlError::new(
            "42704",
            "hstore function identity no longer exists",
        ));
    }
    if op != Operation::Construct && args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let invalid = || SqlError::new("XX000", "invalid bound hstore function values");
    match (op, args) {
        (Operation::Input, [Value::Text(text)]) => {
            Ok(Value::Hstore(oid, super::hstore::input(text)?))
        }
        (Operation::Output, [Value::Hstore(id, value)]) if *id == oid => {
            Ok(Value::Text(value.output()))
        }
        (Operation::Send, [Value::Hstore(id, value)]) if *id == oid => {
            Ok(Value::Bytes(value.encode()))
        }
        (
            Operation::Fetch | Operation::Exists | Operation::Defined | Operation::Delete,
            [Value::Hstore(id, value), Value::Text(key)],
        ) if *id == oid => {
            let entry = value.get(key);
            Ok(match op {
                Operation::Fetch => entry
                    .flatten()
                    .map_or(Value::Null, |v| Value::Text(v.into())),
                Operation::Exists => Value::Bool(entry.is_some()),
                Operation::Defined => Value::Bool(entry.flatten().is_some()),
                Operation::Delete => Value::Hstore(oid, value.delete(key)),
                _ => return Err(invalid()),
            })
        }
        (
            Operation::Contains | Operation::Concat | Operation::Compare,
            [Value::Hstore(a, left), Value::Hstore(b, right)],
        ) if *a == oid && *b == oid => {
            if op == Operation::Compare {
                return Ok(Value::Integer(match left.cmp(right) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }));
            }
            if op == Operation::Contains {
                Ok(Value::Bool(left.contains(right)))
            } else {
                Ok(Value::Hstore(oid, left.concat(right)?))
            }
        }
        (Operation::Construct, [Value::Null, _]) => Ok(Value::Null),
        (Operation::Construct, [Value::Text(key), Value::Text(value)]) => Ok(Value::Hstore(
            oid,
            super::hstore::Hstore::pair(key, Some(value))?,
        )),
        (Operation::Construct, [Value::Text(key), Value::Null]) => {
            Ok(Value::Hstore(oid, super::hstore::Hstore::pair(key, None)?))
        }
        _ => Err(invalid()),
    }
}
