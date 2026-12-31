use super::types::*;
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Alias {
    Procedure = 2202,
    Oper = 2203,
    Operator = 2204,
    Config = 3734,
    Dictionary = 3769,
    Role = 4096,
    Collation = 4191,
}
const ALL: [Alias; 7] = [
    Alias::Procedure,
    Alias::Oper,
    Alias::Operator,
    Alias::Config,
    Alias::Dictionary,
    Alias::Role,
    Alias::Collation,
];
pub fn named(name: &str) -> Option<Alias> {
    ALL.into_iter().find(|k| k.name() == name)
}
pub fn alias(oid: i32) -> Option<Alias> {
    ALL.into_iter().find(|k| *k as i32 == oid)
}
impl Alias {
    pub fn name(self) -> &'static str {
        match self {
            Self::Procedure => "regprocedure",
            Self::Oper => "regoper",
            Self::Operator => "regoperator",
            Self::Config => "regconfig",
            Self::Dictionary => "regdictionary",
            Self::Role => "regrole",
            Self::Collation => "regcollation",
        }
    }
    pub fn input(self, v: &str, c: EvaluationContext) -> Result<u32> {
        if v.len() > 4096 {
            return Err(SqlError::new("54000", "registered name limit exceeded"));
        }
        if v == if matches!(self, Self::Oper | Self::Operator) {
            "0"
        } else {
            "-"
        } {
            return Ok(0);
        }
        if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) {
            return super::oid::parse(v);
        }
        if self == Self::Role {
            let parts = super::regproc::identifiers(v)?;
            let [n] = parts.as_slice() else {
                return Err(SqlError::new("42601", "invalid name syntax"));
            };
            return c
                .relations
                .and_then(|r| r.role_oids.get(n).copied())
                .or_else(|| {
                    PREDEFINED_ROLES
                        .iter()
                        .find_map(|&(name, id)| (name == n).then_some(id))
                })
                .ok_or_else(|| SqlError::new("42704", format!("role \"{n}\" does not exist")));
        }
        let (head, args) = if matches!(self, Self::Operator | Self::Procedure) {
            signature(v, c)?
        } else {
            (v, vec![])
        };
        if matches!(self, Self::Oper | Self::Operator) {
            if let Some(r) = c
                .routines
                .filter(|_| head.starts_with("public.") || c.search_path.public_visible(None))
            {
                let mut matches = r.operators.iter().filter(|(_, op)| {
                    head.strip_prefix("public.").unwrap_or(head) == op.name
                        && (self == Self::Oper || args == op.args.map(|t| t.oid() as u32))
                });
                if let Some((&oid, _)) = matches.next() {
                    if matches.next().is_some() {
                        return Err(SqlError::new(
                            "42725",
                            format!("more than one operator named {v}"),
                        ));
                    }
                    return Ok(oid);
                }
            }
            let name = head.strip_prefix("pg_catalog.").unwrap_or(head);
            let mut items = OPERATORS
                .iter()
                .filter(|&&(_, n, l, r)| name == n && (self == Self::Oper || args == [l, r]));
            let id = items
                .next()
                .ok_or_else(|| SqlError::new("42883", format!("operator does not exist: {v}")))?
                .0;
            if items.next().is_some() {
                return Err(SqlError::new(
                    "42725",
                    format!("more than one operator named {v}"),
                ));
            }
            return Ok(id);
        }
        let names = super::regproc::identifiers(head)?;
        let (schema, name) = match names.as_slice() {
            [n] => ("", n),
            [s, n] => (s.as_str(), n),
            _ => return Err(SqlError::new("42601", "invalid name syntax")),
        };
        let builtins = matches!(schema, "" | "pg_catalog");
        if self == Self::Procedure {
            if builtins {
                for (id, proc_name, types) in catalog_signatures() {
                    if name == proc_name && types.eq(args.iter().copied()) {
                        return Ok(id);
                    }
                }
                if let Some((id, _, _)) = procedures().find(|(_, n, t)| {
                    name == *n && t.iter().map(|x| x.oid() as u32).eq(args.iter().copied())
                }) {
                    return Ok(id);
                }
            }
            if let Some(r) = c
                .relations
                .filter(|_| !schema.is_empty() || c.search_path.public_visible(None))
            {
                let schema = if schema.is_empty() { "public" } else { schema };
                if let Some((id, _)) = r.routines.definitions.iter().find(|(_, d)| {
                    d.schema == schema
                        && d.name == *name
                        && d.types()
                            .iter()
                            .map(|ty| ty.oid() as u32)
                            .eq(args.iter().copied())
                }) {
                    return Ok(*id);
                }
            }
            return Err(SqlError::new(
                "42883",
                format!("function \"{v}\" does not exist"),
            ));
        }
        let (object, items) = self.inventory();
        items
            .iter()
            .find_map(|&(id, n)| (builtins && name == n).then_some(id))
            .ok_or_else(|| SqlError::new("42704", format!("{object} \"{v}\" does not exist")))
    }
    fn inventory(self) -> (&'static str, &'static [(u32, &'static str)]) {
        match self {
            Self::Config => ("text search configuration", &[(3748, "simple")]),
            Self::Dictionary => ("text search dictionary", &[(3765, "simple")]),
            Self::Collation => ("collation", &[(100, "default"), (950, "C"), (951, "POSIX")]),
            _ => unreachable!(),
        }
    }
    pub fn output(self, oid: u32, c: EvaluationContext) -> String {
        let op = matches!(self, Self::Operator | Self::Oper);
        if oid == 0 {
            return if op { "0" } else { "-" }.into();
        }
        if op {
            if let Some(o) = c.routines.and_then(|r| r.operators.get(&oid)) {
                return if self == Self::Operator {
                    o.signature()
                } else {
                    o.name.clone()
                };
            }
            if let Some(&(_, name, left, right)) = OPERATORS.iter().find(|o| o.0 == oid) {
                if self == Self::Oper {
                    return if OPERATORS.iter().filter(|o| o.1 == name).count() > 1 {
                        format!("pg_catalog.{name}")
                    } else {
                        name.into()
                    };
                }
                let left = if left == 0 {
                    "NONE".into()
                } else {
                    super::regtype::output(left, c)
                };
                return format!("{name}({left},{})", super::regtype::output(right, c));
            }
        } else if self == Self::Role {
            if let Some((name, _)) = c
                .relations
                .and_then(|r| r.role_oids.iter().find(|(_, id)| **id == oid))
            {
                return super::regclass::quote(name);
            }
            if let Some(&(name, _)) = PREDEFINED_ROLES.iter().find(|(_, id)| *id == oid) {
                return super::regclass::quote(name);
            }
        } else if self == Self::Procedure {
            if let Some((_, name, args)) = catalog_signatures().find(|p| p.0 == oid) {
                let types = args
                    .map(|id| super::regtype::output(id, c))
                    .collect::<Vec<_>>()
                    .join(",");
                return format!("{}({types})", super::regclass::quote(name));
            }
            let format = |name: &str, types: &[Type]| {
                format!(
                    "{}({})",
                    super::regclass::quote(name),
                    types
                        .iter()
                        .map(|t| super::regtype::output(t.oid() as u32, c))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            };
            if let Some((_, n, t)) = procedures().find(|x| x.0 == oid) {
                return format(n, t);
            }
            if let Some(d) = c.relations.and_then(|r| r.routines.definitions.get(&oid)) {
                let mut out = format(&d.name, &d.types());
                if d.schema != "public" || !c.search_path.public_visible(None) {
                    out = format!("{}.{out}", super::regclass::quote(&d.schema))
                }
                return out;
            }
        } else if let Some((_, name)) = self.inventory().1.iter().find(|(n, _)| *n == oid) {
            return super::regclass::quote(name);
        }
        oid.to_string()
    }
}

fn signature<'a>(v: &'a str, c: EvaluationContext) -> Result<(&'a str, Vec<u32>)> {
    let (n, tail) = v
        .split_once('(')
        .ok_or_else(|| SqlError::new("22P02", "expected a left parenthesis"))?;
    let args = tail
        .trim_end()
        .strip_suffix(')')
        .ok_or_else(|| SqlError::new("22P02", "expected a right parenthesis"))?;
    let mut ids = vec![];
    if !args.trim().is_empty() {
        for arg in args.split(',') {
            if ids.len() >= 100 {
                return Err(SqlError::new("54000", "too many arguments"));
            }
            ids.push(if arg.trim().eq_ignore_ascii_case("none") {
                0
            } else {
                super::regtype::input(arg.trim(), c)?
            })
        }
    }
    Ok((n.trim(), ids))
}
fn procedures() -> impl Iterator<Item = (u32, &'static str, &'static [Type])> {
    super::engine::builtin_signatures()
        .iter()
        .map(|&(id, _, _, args, _)| (id, super::functions::name_for_oid(id).unwrap(), args))
        .chain([(super::functions::Function::Now as u32, "now", &[][..])])
}

// PostgreSQL 18.7 pg_authid.dat. These names can be referenced by OID
// aliases without granting any privileges to a session.
const PREDEFINED_ROLES: &[(&str, u32)] = &[
    ("pg_database_owner", 6171),
    ("pg_read_all_data", 6181),
    ("pg_write_all_data", 6182),
    ("pg_monitor", 3373),
    ("pg_read_all_settings", 3374),
    ("pg_read_all_stats", 3375),
    ("pg_stat_scan_tables", 3377),
    ("pg_read_server_files", 4569),
    ("pg_write_server_files", 4570),
    ("pg_execute_server_program", 4571),
    ("pg_signal_backend", 4200),
    ("pg_checkpoint", 4544),
    ("pg_maintain", 6337),
    ("pg_use_reserved_connections", 4550),
    ("pg_create_subscription", 6304),
    ("pg_signal_autovacuum_worker", 6392),
];

const OPERATORS: &[(u32, &str, u32, u32)] = &[
    (596, "|/", 0, 701),
    (597, "||/", 0, 701),
    (550, "+", 21, 21),
    (551, "+", 23, 23),
    (684, "+", 20, 20),
    (554, "-", 21, 21),
    (555, "-", 23, 23),
    (685, "-", 20, 20),
    (526, "*", 21, 21),
    (514, "*", 23, 23),
    (686, "*", 20, 20),
    (527, "/", 21, 21),
    (528, "/", 23, 23),
    (687, "/", 20, 20),
    (94, "=", 21, 21),
    (96, "=", 23, 23),
    (410, "=", 20, 20),
    (98, "=", 25, 25),
];

pub fn cast(value: Value, target: Type, c: EvaluationContext) -> Result<Value> {
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Registered(k, id), Type::Registered(other)) if k == other => {
            Ok(Value::Registered(k, id))
        }
        (Value::Text(v), Type::Registered(k)) => Ok(Value::Registered(k, k.input(&v, c)?)),
        (Value::Integer(v), Type::Registered(k)) => Ok(Value::Registered(
            k,
            u32::try_from(v).map_err(|_| SqlError::new("22003", "OID out of range"))?,
        )),
        (Value::Registered(_, v), Type::Oid | Type::Int8) => Ok(Value::Integer(v.into())),
        (Value::Registered(_, v), Type::Int4) => Ok(Value::Integer(v as i32 as i64)),
        (Value::Registered(k, v), Type::Text) => Ok(Value::Text(k.output(v, c))),
        _ => Err(SqlError::new("0A000", "unsupported registered type cast")),
    }
}

pub fn lookup(name: &str) -> Option<(Type, bool)> {
    let local = name.strip_prefix("pg_catalog.").unwrap_or(name);
    let ty = local.strip_prefix("to_").unwrap_or(local);
    if !ty.starts_with("reg") {
        return None;
    }
    let soft = ty != local;
    let ty = if ty == "regtypemod" && soft {
        Type::Int4
    } else {
        Type::named(ty).ok()?
    };
    Some((ty, soft))
}
pub fn resolve(input: Value, target: Type, soft: bool, c: EvaluationContext) -> Result<Value> {
    let Value::Text(text) = input else {
        return Ok(Value::Null);
    };
    let result = match target {
        Type::Int4 => super::parser::parse_type_name_with_path(
            &text,
            c.enums.unwrap_or_else(|| super::enums::empty_registry()),
            c.search_path,
        )
        .map(|t| Value::Integer(t.typmod().into())),
        _ => cast_context(Value::Text(text), Type::Unknown, target, true, c),
    };
    match result {
        Err(e)
            if soft
                && matches!(
                    e.code,
                    "42704" | "42883" | "42P01" | "3F000" | "22P02" | "42601" | "42725"
                ) =>
        {
            Ok(Value::Null)
        }
        r => r,
    }
}

fn catalog_signatures() -> impl Iterator<Item = (u32, &'static str, impl Iterator<Item = u32>)> {
    super::type_metadata::raw_signatures()
        .chain(super::aggregate_catalog::signatures())
        .map(|(id, name, args)| (id, name, super::type_metadata::argument_ids(args)))
}
