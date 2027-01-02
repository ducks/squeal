use super::{
    routines::{Definition, Registry},
    types::*,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub commutator: Option<String>,
    pub negator: Option<String>,
    pub merges: Option<bool>,
    pub hashes: Option<bool>,
    pub restrict: Option<String>,
    pub join: Option<String>,
}
#[derive(Debug, Clone)]
pub enum Action {
    Invalid,
    Comment,
    Create(String, Options),
    Alter(Options),
    Drop,
}
#[derive(Debug, Clone)]
pub struct Command {
    pub schema: Option<String>,
    pub warnings: Vec<String>,
    pub name: String,
    pub args: [Type; 2],
    pub action: Action,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    #[serde(default = "bootstrap")]
    pub owner: u32,
    pub name: String,
    pub args: [Type; 2],
    pub code: u32,
    pub links: [u32; 2],
    pub planner: [u32; 2],
    pub hashes: bool,
    pub merges: bool,
}
impl Operator {
    pub fn signature(&self) -> String {
        format!(
            "{}({},{})",
            self.name,
            if self.args[0] == Type::Unknown {
                "NONE"
            } else {
                self.args[0].display_name()
            },
            self.args[1].display_name()
        )
    }
    pub fn result(&self, r: &Registry) -> Option<Type> {
        if self.code < 16384 {
            return FUNCTIONS
                .iter()
                .find(|f| f.0 == self.code && f.2 == self.args)
                .map(|f| f.3);
        }
        r.definitions
            .get(&self.code)?
            .sql
            .as_ref()
            .map(|s| s.result)
    }
    pub fn peer_args(&self, i: usize) -> [Type; 2] {
        if i == 0 {
            [self.args[1], self.args[0]]
        } else {
            self.args
        }
    }
}

const COMPARISONS: [&str; 6] = ["int8eq", "int8ne", "int8lt", "int8gt", "int8le", "int8ge"];
pub fn comparison(name: &str) -> u32 {
    467 + COMPARISONS
        .iter()
        .position(|n| *n == name)
        .expect("validated comparison") as u32
}
pub fn builtin(oid: u32) -> Option<&'static str> {
    if let Some(f) = FUNCTIONS.iter().find(|f| f.0 == oid) {
        return Some(f.1);
    }
    match oid {
        467..=472 => Some(COMPARISONS[(oid - 467) as usize]),
        101 => Some("eqsel"),
        102 => Some("neqsel"),
        103 => Some("scalarltsel"),
        104 => Some("scalargtsel"),
        105 => Some("eqjoinsel"),
        106 => Some("neqjoinsel"),
        107 => Some("scalarltjoinsel"),
        108 => Some("scalargtjoinsel"),
        336 => Some("scalarlesel"),
        337 => Some("scalargesel"),
        386 => Some("scalarlejoinsel"),
        398 => Some("scalargejoinsel"),
        1302 => Some("contsel"),
        1303 => Some("contjoinsel"),
        _ => None,
    }
}
fn params(i: usize) -> &'static [Type] {
    use Type::*;
    if i == 0 {
        &[Internal, Oid, Internal, Int4]
    } else {
        &[Internal, Oid, Internal, Int2, Internal]
    }
}
pub fn support(d: &Definition) -> bool {
    d.sql
        .as_ref()
        .is_some_and(|s| s.internal && s.result == Type::Float8)
        && (0..2).any(|i| builtin(1302 + i as u32) == Some(&d.body) && d.types() == params(i))
}
pub fn planner(r: &Registry, name: &str, i: usize) -> Result<u32> {
    let oid = 1302 + i as u32;
    if name == "none" {
        return Ok(0);
    }
    let equality = [101, 105][i];
    if builtin(equality) == Some(name) {
        return Ok(equality);
    }
    if builtin(oid) == Some(name) {
        return Ok(oid);
    }
    r.resolve_signature("public", name, params(i))
        .filter(|id| support(&r.definitions[id]))
        .ok_or_else(|| {
            SqlError::new(
                "42883",
                format!(
                    "function {name}({}) does not exist",
                    params(i)
                        .iter()
                        .map(|t| t.display_name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })
}
pub fn validate(r: &Registry) -> Result<()> {
    let invalid = || SqlError::new("54000", "invalid stored binary operator");
    let mut names = BTreeSet::new();
    if r.operators.len() > 128 {
        return Err(invalid());
    }
    for (&id, o) in &r.operators {
        if id < 16384
            || o.name.is_empty()
            || o.name.len() > 63
            || !o.name.chars().all(|c| "<>=!|#@~%^&?-*".contains(c))
            || !names.insert((&o.name, o.args.map(|t| t.oid())))
            || o.links[1] == id
        {
            return Err(invalid());
        }
        if o.code != 0 {
            if o.result(r).is_none()
                || o.code >= 16384
                    && !r
                        .definitions
                        .get(&o.code)
                        .is_some_and(|d| d.schema == "public" && d.types() == args(&o.args))
            {
                return Err(invalid());
            }
            if (o.hashes || o.merges || o.links[1] != 0 || o.planner != [0, 0])
                && o.result(r) != Some(Type::Bool)
            {
                return Err(SqlError::new("42P13", "operator must return boolean"));
            }
        }
        for i in 0..2 {
            let f = o.planner[i];
            if f != 0
                && f != 1302 + i as u32
                && f != [101, 105][i]
                && !r
                    .definitions
                    .get(&f)
                    .is_some_and(|d| support(d) && d.types() == params(i))
            {
                return Err(invalid());
            }
            if o.links[i] != 0 {
                let peer = r.operators.get(&o.links[i]).ok_or_else(invalid)?;
                if peer.links[i] != id
                    || peer.args != o.peer_args(i)
                    || peer.code != 0 && o.code != 0 && peer.result(r) != o.result(r)
                {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

const PATH: Type = Type::Scalar(super::discovery::Kind::Path);
const FUNCTIONS: &[(u32, &str, [Type; 2], Type)] = &[
    (
        2331,
        "unnest",
        [Type::Unknown, Type::AnyArray],
        Type::AnyElement,
    ),
    (65, "int4eq", [Type::Int4; 2], Type::Bool),
    (144, "int4ne", [Type::Int4; 2], Type::Bool),
    (181, "int4mi", [Type::Int4; 2], Type::Int4),
    (177, "int4pl", [Type::Int4; 2], Type::Int4),
    (1906, "int8xor", [Type::Int8; 2], Type::Int8),
    (973, "path_inter", [PATH; 2], Type::Bool),
    (
        1376,
        "factorial",
        [Type::Unknown, Type::Int8],
        Type::Numeric,
    ),
];

pub(super) fn function_result(name: &str, types: &[Type]) -> Option<Type> {
    FUNCTIONS
        .iter()
        .find(|f| f.1 == name && args(&f.2) == types)
        .map(|f| f.3)
}

pub fn resolve(name: &str, args: [Type; 2]) -> Option<u32> {
    FUNCTIONS
        .iter()
        .find(|f| f.1 == name && f.2 == args)
        .map(|f| f.0)
}
pub fn args(types: &[Type; 2]) -> &[Type] {
    if types[0] == Type::Unknown {
        &types[1..]
    } else {
        types
    }
}
// Resolve an exact base-type signature before considering any implicit cast.
// A public equality overload must never intercept built-in comparisons.
pub(super) fn base_comparison(
    op: &str,
    left: super::bind::Bound,
    right: super::bind::Bound,
    context: BindingContext,
    position: usize,
) -> Result<super::bind::Bound> {
    let op = if op == "!=" { "<>" } else { op };
    let missing = || {
        let label = |ty: Type| {
            context.enums.map_or_else(
                || ty.display_name().to_owned(),
                |types| super::base::name(ty, types),
            )
        };
        SqlError::new("42883", format!("operator does not exist: {} {op} {}", label(left.ty), label(right.ty))).at(position)
            .hint("No operator matches the given name and argument types. You might need to add explicit type casts.")
    };
    let registry = context
        .routines
        .filter(|_| context.search_path.public_visible(None))
        .ok_or_else(missing)?;
    let operator = registry
        .operators
        .values()
        .find(|o| {
            o.name == op
                && o.code != 0
                && o.args
                    .iter()
                    .zip([left.ty, right.ty])
                    .all(|(want, got)| *want == got || got == Type::Unknown)
        })
        .ok_or_else(missing)?;
    let def = registry
        .definitions
        .get(&operator.code)
        .ok_or_else(missing)?;
    let mut call = super::routines::bind_call(
        op,
        std::iter::once((operator.code, def)),
        vec![left, right],
        context,
    )?;
    call.label = "?column?".into();
    Ok(call)
}

pub fn bind(
    name: &str,
    values: Vec<super::bind::Bound>,
    context: BindingContext,
) -> Result<super::bind::Bound> {
    use super::bind::{Bound, Kind, coerce};
    let missing = || SqlError::new("42883", format!("operator does not exist: {name}"));
    let r = context.routines.ok_or_else(missing)?;
    let arity = values.len();
    let mut candidates = r
        .operators
        .values()
        .filter(|o| o.name == name && o.code != 0 && args(&o.args).len() == arity);
    if let Some(op) = candidates.clone().find(|o| {
        o.code < 16384
            && args(&o.args).iter().zip(&values).all(|(a, v)| {
                *a == v.ty
                    || v.ty == Type::Unknown
                    || *a == Type::Int8 && matches!(v.ty, Type::Int2 | Type::Int4)
            })
    }) {
        let mut vals = values
            .into_iter()
            .zip(args(&op.args))
            .map(|(v, t)| coerce(v, *t))
            .collect::<Result<Vec<_>>>()?;
        if op.code == 1376 {
            return super::numeric::rounding::Op::Factorial.bind("?column?", vals);
        }
        let right = vals.pop().ok_or_else(missing)?;
        let left = vals.pop().ok_or_else(missing)?;
        let key = match op.code {
            65 => "=",
            144 => "<>",
            177 => "+",
            181 => "-",
            1906 => "#",
            973 => "path_inter",
            _ => return Err(missing()),
        };
        return Ok(Bound {
            label: "?column?".into(),
            ty: op.result(r).ok_or_else(missing)?,
            kind: Kind::Binary(key.into(), Box::new(left), Box::new(right)),
        });
    }
    let mut call = super::routines::bind_call(
        name,
        candidates
            .by_ref()
            .filter_map(|o| r.definitions.get(&o.code).map(|d| (o.code, d))),
        values,
        context,
    )?;
    call.label = "?column?".into();
    Ok(call)
}

#[derive(Clone, Debug)]
pub enum Target {
    Update(super::relation::RelationName),
    Type(Type),
    Routine(super::relation::RelationName, Vec<Type>, bool),
    Schema(String, u8),
}
#[derive(Clone, Debug)]
pub struct Grant {
    pub grant: bool,
    pub object: Target,
    pub role: String,
}

fn bootstrap() -> u32 {
    10
}

pub(super) fn unnest_prefix(name: &str, context: BindingContext) -> bool {
    let Some(op) = name.strip_prefix("\0prefix.") else {
        return false;
    };
    context.search_path.public_visible(None)
        && context.routines.is_some_and(|r| {
            r.operators.values().any(|o| {
                o.name == op && o.code == 2331 && o.args == [Type::Unknown, Type::AnyArray]
            })
        })
}
