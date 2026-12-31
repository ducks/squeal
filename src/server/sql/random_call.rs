use super::{
    bind::{Bound, Kind, coerce_with_context},
    float8::Float8,
    functions::Function,
    random_stream::Stream,
    types::*,
};

pub(super) fn bind(
    f: Function,
    name: &str,
    args: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    use Type::*;
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    let (input, ty) = match (f, args.as_slice()) {
        (Function::Random, []) => {
            return Ok(Bound {
                kind: Kind::Random,
                ty: Type::Float8,
                label: name.into(),
            });
        }
        (Function::Random, [a, b]) => {
            let input = match (a.ty.numeric_base(), b.ty.numeric_base()) {
                (Unknown | Int2, Unknown | Int2) => {
                    return Err(SqlError::new(
                        "42725",
                        format!(
                            "function random({}, {}) is not unique",
                            a.ty.display_name(),
                            b.ty.display_name()
                        ),
                    )
                    .at(position));
                }
                (
                    Int2 | Int4 | Int8 | Numeric | Unknown,
                    Int2 | Int4 | Int8 | Numeric | Unknown,
                ) => {
                    if a.ty.is_numeric() || b.ty.is_numeric() {
                        Numeric
                    } else if a.ty == Int8 || b.ty == Int8 {
                        Int8
                    } else {
                        Int4
                    }
                }
                _ => return Err(invalid()),
            };
            (input, input)
        }
        (Function::RandomNormal, [_, _]) => (Float8, Float8),
        (Function::SetSeed, [_]) => (Float8, Void),
        _ => return Err(invalid()),
    };
    let values = args
        .into_iter()
        .map(|a| {
            if !matches!(
                a.ty.numeric_base(),
                Int2 | Int4 | Int8 | Float4 | Float8 | Numeric | Unknown
            ) {
                return Err(invalid());
            }
            coerce_with_context(a, input, context)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Identifier(f, values, false),
        ty,
        label: name.into(),
    })
}

pub(super) fn evaluate(f: Function, values: &[Value], context: EvaluationContext) -> Result<Value> {
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let fallback;
    let stream = if let Some(stream) = context.txid.and_then(|tx| tx.random.as_deref()) {
        stream
    } else {
        if f == Function::SetSeed {
            return Err(SqlError::new("0A000", "setseed requires a session"));
        }
        fallback = Stream::default();
        &fallback
    };
    Ok(match (f, values) {
        (Function::Random, []) => Value::Float8(Float8::new(stream.uniform()?)),
        (Function::Random, [Value::Integer(a), Value::Integer(b)]) => {
            Value::Integer(stream.integer(*a, *b)?)
        }
        (Function::Random, [Value::Numeric(a), Value::Numeric(b)]) => {
            Value::Numeric(stream.numeric(a, b)?)
        }
        (Function::RandomNormal, [Value::Float8(mean), Value::Float8(sd)]) => {
            Value::Float8(Float8::new(mean.get() + sd.get() * stream.normal()?))
        }
        (Function::SetSeed, [Value::Float8(seed)]) => {
            stream.seed(seed.get())?;
            Value::Text(String::new())
        }
        _ => {
            return Err(SqlError::new(
                "XX000",
                "invalid bound random function arguments",
            ));
        }
    })
}
