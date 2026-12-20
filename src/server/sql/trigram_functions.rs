use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Show,
    Similarity,
    Distance,
}
impl Operation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Show => "show_trgm",
            Self::Similarity => "similarity",
            Self::Distance => "similarity_dist",
        }
    }
}

pub fn identity_valid(
    op: Operation,
    extension: u32,
    function: u32,
    registry: &super::enums::Registry,
) -> bool {
    registry.pg_trgm.as_ref().is_some_and(|t| {
        t.extension_oid == extension && t.functions.get(op.name()) == Some(&function)
    })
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
    let op = match local {
        "show_trgm" => Operation::Show,
        "similarity" => Operation::Similarity,
        "similarity_dist" => Operation::Distance,
        _ => return Err(missing()),
    };
    let installed = context
        .enums
        .and_then(|r| r.pg_trgm.as_ref())
        .filter(|_| context.search_path.public_visible(schema))
        .ok_or_else(missing)?;
    if args.len() != if op == Operation::Show { 1 } else { 2 } {
        return Err(missing());
    }
    let args = args
        .into_iter()
        .map(|arg| {
            if !matches!(
                arg.ty,
                Type::Unknown | Type::Text | Type::Name | Type::Varchar(_)
            ) {
                return Err(missing());
            }
            coerce_with_context(arg, Type::Text, context)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Bound {
        ty: if op == Operation::Show {
            Type::Array(super::array::Element::Text)
        } else {
            Type::Float4
        },
        label: local.into(),
        kind: Kind::TrigramCall(
            op,
            installed.extension_oid,
            installed.functions[op.name()],
            args,
        ),
    })
}

pub fn evaluate(
    op: Operation,
    extension: u32,
    function: u32,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if !context
        .enums
        .is_some_and(|r| identity_valid(op, extension, function, r))
    {
        return Err(SqlError::new(
            "42704",
            "pg_trgm function identity no longer exists",
        ));
    }
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    match (op, args) {
        (Operation::Show, [Value::Text(text)]) => {
            let grams = super::trigram::extract(text)?;
            let array = super::array::Array {
                element: super::array::Element::Text,
                dimensions: if grams.is_empty() {
                    vec![]
                } else {
                    vec![super::array::Dimension {
                        length: grams.len(),
                        lower: 1,
                    }]
                },
                values: grams
                    .into_iter()
                    .map(|g| Value::Text(String::from_utf8(g.to_vec()).expect("ASCII trigrams")))
                    .collect(),
            };
            if !super::array::valid(&array, super::array::Element::Text) {
                return Err(SqlError::new(
                    "54000",
                    "trigram array exceeds supported array limits",
                ));
            }
            Ok(Value::Array(Box::new(array)))
        }
        (Operation::Similarity | Operation::Distance, [Value::Text(a), Value::Text(b)]) => {
            let value = if op == Operation::Similarity {
                super::trigram::similarity(a, b)?
            } else {
                super::trigram::distance(a, b)?
            };
            Ok(Value::Float4(super::float4::Float4::new(value)))
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid bound trigram function values",
        )),
    }
}
