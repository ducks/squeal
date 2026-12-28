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
    Create(String, Options),
    Alter(Options),
    Drop,
}
#[derive(Debug, Clone)]
pub struct Command {
    pub name: String,
    pub args: [Type; 2],
    pub action: Action,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operator {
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
            self.args[0].display_name(),
            self.args[1].display_name()
        )
    }
    pub fn result(&self, r: &Registry) -> Option<Type> {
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
            || !o.name.chars().all(|c| "<>=!|#@~%^&?".contains(c))
            || !names.insert((&o.name, o.args.map(|t| t.oid())))
            || o.links[1] == id
        {
            return Err(invalid());
        }
        if o.code != 0 {
            let d = r.definitions.get(&o.code).ok_or_else(invalid)?;
            if d.schema != "public" || d.types() != o.args || o.result(r).is_none() {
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
