//! PostgreSQL aggregate metadata. Descriptors do not enable calls to
//! transition functions or change which aggregates the executor supports.
use super::{Type, Value, discovery};
mod data;
pub(super) use data::FIELDS;

// Catalog order, with transition function links and state fields grouped.
struct Aggregate(
    u32,
    u8,
    i64,
    [u32; 8],
    bool,
    bool,
    u8,
    u8,
    [i64; 5],
    Option<&'static str>,
    Option<&'static str>,
);

pub(super) fn rows() -> Vec<Vec<Value>> {
    let text = |s: Option<&str>| s.map_or(Value::Null, |s| Value::Text(s.into()));
    data::AGGREGATES
        .iter()
        .map(
            |&Aggregate(
                oid,
                kind,
                direct,
                functions,
                extra,
                mextra,
                modify,
                mmodify,
                state,
                init,
                minit,
            )| {
                let mut row = vec![
                    Value::Procedure(oid),
                    Value::Byte(kind),
                    Value::Integer(direct),
                ];
                row.extend(functions.map(Value::Procedure));
                row.extend([
                    Value::Bool(extra),
                    Value::Bool(mextra),
                    Value::Byte(modify),
                    Value::Byte(mmodify),
                ]);
                row.extend(state.map(Value::Integer));
                row.extend([text(init), text(minit)]);
                row
            },
        )
        .collect()
}

// OID, SQL name, result, source, volatility, strictness, parallelism,
// kind, leakproofness, argument vector and regproc name ambiguity.
struct Procedure(
    u32,
    &'static str,
    u32,
    &'static str,
    u8,
    bool,
    u8,
    u8,
    bool,
    &'static str,
    bool,
);

pub(super) fn procedures() -> impl Iterator<Item = Vec<Value>> {
    data::PROCEDURES.iter().chain(SUPPORT).map(
        |&Procedure(oid, name, result, src, vol, strict, parallel, kind, leak, args, _)| {
            vec![
                Value::Integer(oid.into()),
                Value::Text(name.into()),
                Value::Integer(11),
                Value::Integer(result.into()),
                Value::Integer(args.split_ascii_whitespace().count() as i64),
                Value::Text(src.into()),
                Value::Byte(vol),
                Value::Bool(strict),
                Value::Bool(false),
                Value::Byte(parallel),
                Value::Byte(kind),
                Value::Bool(false),
                Value::Bool(leak),
                Value::Scalar(discovery::Kind::OidVector, args.into()),
                Value::Integer(12),
                Value::Integer(if matches!(oid, 3971 | 3987) { 2276 } else { 0 }),
            ]
        },
    )
}

pub(super) fn name(oid: u32) -> Option<(&'static str, bool)> {
    if let Some(p) = SUPPORT.iter().find(|p| p.0 == oid) {
        return Some((p.1, p.10));
    }
    data::PROCEDURES
        .binary_search_by_key(&oid, |p| p.0)
        .ok()
        .map(|i| {
            let p = &data::PROCEDURES[i];
            (p.1, p.10)
        })
}

pub(super) fn lookup(name: &str) -> Option<(u32, bool)> {
    data::PROCEDURES
        .iter()
        .chain(SUPPORT)
        .find_map(|p| (p.1 == name).then_some((p.0, p.10)))
}

/// Look up a transition or final function by its complete signature.
pub(super) fn support(name: &str, args: &[Type]) -> Option<(u32, bool)> {
    let vector = args
        .iter()
        .map(|ty| ty.oid().to_string())
        .collect::<Vec<_>>()
        .join(" ");
    data::PROCEDURES
        .iter()
        .find(|p| p.1 == name && p.7 == b'f' && p.9 == vector)
        .map(|p| (p.2, p.5))
}

// User declarations keep distinct function identities even for overloaded names.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub schema: String,
    pub namespace: u32,
    pub name: String,
    pub args: Vec<Type>,
    pub result: Type,
    pub options: super::parser::aggregate::Options,
    pub functions: [u32; 8],
    pub comment: Option<String>,
}
impl Definition {
    pub(super) fn kind(&self) -> u8 {
        if self.options.hypothetical {
            b'h'
        } else if self.options.direct.is_some() {
            b'o'
        } else {
            b'n'
        }
    }
    pub(super) fn arguments(&self) -> String {
        let mut names: Vec<_> = self
            .args
            .iter()
            .map(|t| {
                if *t == Type::Any {
                    "\"any\"".to_owned()
                } else {
                    t.display_name().to_owned()
                }
            })
            .collect();
        if let Some(last) = names.last_mut().filter(|_| self.options.variadic) {
            *last = format!("VARIADIC {last}");
        }
        match self.options.direct {
            None => names.join(", "),
            Some(n) if n == names.len() && self.options.variadic => {
                format!("{} ORDER BY {}", names.join(", "), names.last().unwrap())
            }
            Some(0) => format!("ORDER BY {}", names.join(", ")),
            Some(n) => format!(
                "{} ORDER BY {}",
                names[..n].join(", "),
                names[n..].join(", ")
            ),
        }
    }
    pub(super) fn row(&self, oid: u32) -> Vec<Value> {
        let o = &self.options;
        let mut row = vec![
            Value::Procedure(oid),
            Value::Byte(self.kind()),
            Value::Integer(o.direct.unwrap_or(0) as i64),
        ];
        row.extend(self.functions.map(Value::Procedure));
        row.extend([
            Value::Bool(o.final_extra),
            Value::Bool(false),
            Value::Byte(o.final_modify),
            Value::Byte(b'r'),
            Value::Integer(0),
            Value::Integer(o.state.unwrap().oid().into()),
            Value::Integer(o.space.into()),
            Value::Integer(o.moving.map_or(0, |t| t.oid().into())),
            Value::Integer(0),
            o.init.clone().map_or(Value::Null, Value::Text),
            Value::Null,
        ]);
        row
    }
    pub(super) fn procedure(&self, oid: u32) -> Vec<Value> {
        let args = self
            .args
            .iter()
            .map(|t| t.oid().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let variadic = if self.options.variadic {
            match self.args.last() {
                Some(Type::Any) => Type::Any.oid(),
                Some(Type::AnyArray) => Type::AnyElement.oid(),
                Some(Type::AnyCompatibleArray) => Type::AnyCompatible.oid(),
                _ => 0,
            }
        } else {
            0
        };
        vec![
            Value::Integer(oid.into()),
            Value::Text(self.name.clone()),
            Value::Integer(self.namespace.into()),
            Value::Integer(self.result.oid().into()),
            Value::Integer(self.args.len() as i64),
            Value::Text("aggregate_dummy".into()),
            Value::Byte(b'i'),
            Value::Bool(false),
            Value::Bool(false),
            Value::Byte(self.options.parallel),
            Value::Byte(b'a'),
            Value::Bool(false),
            Value::Bool(false),
            Value::Scalar(discovery::Kind::OidVector, args),
            Value::Integer(12),
            Value::Integer(variadic.into()),
        ]
    }
}

// Additional built-in support procedures from the pinned pg_proc.dat.
const SUPPORT: &[Procedure] = &[
    Procedure(
        176, "int2pl", 21, "int2pl", b'i', true, b's', b'f', false, "21 21", false,
    ),
    Procedure(
        177, "int4pl", 23, "int4pl", b'i', true, b's', b'f', false, "23 23", false,
    ),
    Procedure(
        213, "int2um", 21, "int2um", b'i', true, b's', b'f', false, "21", false,
    ),
    Procedure(
        218, "float8pl", 701, "float8pl", b'i', true, b's', b'f', false, "701 701", false,
    ),
    Procedure(
        219, "float8mi", 701, "float8mi", b'i', true, b's', b'f', false, "701 701", false,
    ),
    Procedure(
        766, "int4inc", 23, "int4inc", b'i', true, b's', b'f', false, "23", false,
    ),
    Procedure(
        1724,
        "numeric_add",
        1700,
        "numeric_add",
        b'i',
        true,
        b's',
        b'f',
        false,
        "1700 1700",
        false,
    ),
    Procedure(
        3970,
        "ordered_set_transition",
        2281,
        "ordered_set_transition",
        b'i',
        false,
        b's',
        b'f',
        false,
        "2281 2276",
        false,
    ),
    Procedure(
        3971,
        "ordered_set_transition_multi",
        2281,
        "ordered_set_transition_multi",
        b'i',
        false,
        b's',
        b'f',
        false,
        "2281 2276",
        false,
    ),
    Procedure(
        3973,
        "percentile_disc_final",
        2283,
        "percentile_disc_final",
        b'i',
        false,
        b's',
        b'f',
        false,
        "2281 701 2283",
        false,
    ),
    Procedure(
        3987,
        "rank_final",
        20,
        "hypothetical_rank_final",
        b'i',
        false,
        b's',
        b'f',
        false,
        "2281 2276",
        false,
    ),
];
pub(super) fn support_oid(name: &str, args: &[Type]) -> Option<u32> {
    let types = args
        .iter()
        .map(|t| t.oid().to_string())
        .collect::<Vec<_>>()
        .join(" ");
    data::PROCEDURES
        .iter()
        .chain(SUPPORT)
        .find(|p| {
            p.1 == name
                && p.7 == b'f'
                && (p.9 == types || p.0 == 3970 && matches!(args, [Type::Internal, _]))
        })
        .map(|p| p.0)
}

pub(super) fn describe(
    oid: u32,
    function: super::functions::Function,
    context: super::EvaluationContext,
) -> super::types::Result<Value> {
    use super::functions::Function::*;
    let arguments = function == RoutineArguments;
    if let Some(r) = context.routines {
        if let Some(d) = r.definitions.get(&oid) {
            return d.describe(function, context);
        }
        if let Some(a) = r.aggregates.get(&oid) {
            return match function {
                RoutineArguments => Ok(Value::Text(a.arguments())),
                RoutineResult => {
                    super::column_functions::format_type(a.result.oid() as u32, None, context)
                        .map(Value::Text)
                }
                RoutineDefinition => Err(super::types::SqlError::new(
                    "42809",
                    format!("\"{}\" is an aggregate function", a.name),
                )),
                _ => Ok(Value::Bool(
                    a.schema == "public" && context.search_path.public_visible(None),
                )),
            };
        }
    }
    if function == RoutineResult {
        let result = data::PROCEDURES
            .iter()
            .chain(SUPPORT)
            .find(|p| p.0 == oid)
            .map(|p| p.2)
            .or_else(|| {
                super::engine::builtin_signatures()
                    .iter()
                    .find(|p| p.0 == oid)
                    .map(|p| p.2.oid() as u32)
            });
        return match result {
            Some(ty) => super::column_functions::format_type(ty, None, context).map(Value::Text),
            None => Ok(Value::Null),
        };
    }
    if function == RoutineDefinition {
        if super::functions::name_for_oid(oid).is_some() {
            return Err(super::types::SqlError::new(
                "0A000",
                "built-in definitions are not supported",
            ));
        }
        return Ok(Value::Null);
    }
    let ids = if let Some(p) = data::PROCEDURES.iter().chain(SUPPORT).find(|p| p.0 == oid) {
        p.9.split_ascii_whitespace()
            .map(|s| s.parse::<u32>().expect("catalog type"))
            .collect::<Vec<_>>()
    } else if let Some((_, _, _, args, _)) = super::engine::builtin_signatures()
        .iter()
        .find(|p| p.0 == oid)
    {
        args.iter().map(|t| t.oid() as u32).collect()
    } else {
        return Ok(Value::Null);
    };
    if !arguments {
        return Ok(Value::Bool(true));
    }
    Ok(Value::Text(
        ids.into_iter()
            .map(|id| super::column_functions::format_type(id, None, context))
            .collect::<super::types::Result<Vec<_>>>()?
            .join(", "),
    ))
}

pub(super) fn signatures() -> impl Iterator<Item = (u32, &'static str, &'static str)> {
    data::PROCEDURES
        .iter()
        .chain(SUPPORT)
        .map(|p| (p.0, p.1, p.9))
}
