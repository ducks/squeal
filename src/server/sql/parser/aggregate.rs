use super::*;
use crate::sql::{SearchPath, engine::Catalog};

pub(super) fn builtin_name(name: &str) -> bool {
    matches!(
        name,
        "count"
            | "sum"
            | "avg"
            | "variance"
            | "var_samp"
            | "var_pop"
            | "stddev"
            | "stddev_samp"
            | "stddev_pop"
            | "bool_or"
            | "bool_and"
            | "every"
            | "min"
            | "max"
            | "array_agg"
            | "range_agg"
            | "range_intersect_agg"
            | "string_agg"
            | "json_agg"
    )
}

#[derive(Clone, Debug)]
pub enum Ddl {
    Create {
        name: RelationName,
        input: Option<Type>,
        state: Type,
        transition: RelationName,
        final_fn: Option<RelationName>,
    },
    Drop(RelationName, Vec<Type>),
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "user-defined aggregates are not supported")
}

impl Parser<'_> {
    pub(super) fn create_aggregate(&mut self) -> Result<Statement> {
        let name = self.relation_name()?;
        self.expect("(")?;
        if self.is("*") {
            return Err(unsupported());
        }
        let (mut input, mut state, mut transition, mut final_fn) = (None, None, None, None);
        loop {
            let option = self.identifier()?;
            if !self.eat("=") {
                // Modern signatures and ordered-set aggregates are out of scope.
                return Err(unsupported());
            }
            match option.as_str() {
                "basetype" => {
                    input = Some(if self.eat("any") {
                        None
                    } else if matches!(self.tokens.get(self.cursor).map(|t| &t.kind),Some(TokenKind::String(s)) if s.eq_ignore_ascii_case("any"))
                    {
                        self.cursor += 1;
                        None
                    } else {
                        Some(self.datatype()?)
                    });
                }
                "stype" => state = Some(self.datatype()?),
                "sfunc" => transition = Some(self.relation_name()?),
                "finalfunc" => final_fn = Some(self.relation_name()?),
                "initcond" => {
                    self.string_literal()?;
                }
                _ => return Err(unsupported()),
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        let required =
            |label| SqlError::new("42P13", format!("aggregate {label} must be specified"));
        Ok(Statement::AggregateDdl(Box::new(Ddl::Create {
            name,
            state: state.ok_or_else(|| required("stype"))?,
            transition: transition.ok_or_else(|| required("sfunc"))?,
            input: input.ok_or_else(|| required("input type"))?,
            final_fn,
        })))
    }

    pub(super) fn drop_aggregate(&mut self) -> Result<Statement> {
        if self.is("if") {
            return Err(unsupported());
        }
        let name = self.relation_name()?;
        self.expect("(")?;
        let mut args = Vec::new();
        if !self.eat("*") {
            loop {
                if args.len() == crate::sql::routines::MAX_ARGS {
                    return Err(SqlError::new("54000", "too many aggregate arguments"));
                }
                args.push(self.datatype()?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        if !self.eat("cascade") {
            self.eat("restrict");
        }
        Ok(Statement::AggregateDdl(Box::new(Ddl::Drop(name, args))))
    }
}

fn signature(catalog: &Catalog, name: &RelationName, args: &[Type]) -> String {
    let types = args
        .iter()
        .map(|ty| {
            catalog
                .enum_types()
                .definitions
                .get(&(ty.oid() as u32))
                .map_or_else(|| ty.display_name(), |d| d.name.as_str())
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}({types})")
}

// Exact support signatures only. The extra arithmetic signatures describe
// catalog types for DDL validation, never new executable routines.
fn builtin_result(name: &str, args: &[Type]) -> Option<Type> {
    use Type::*;
    if let Some(result) = crate::sql::operator::function_result(name, args) {
        return Some(result);
    }
    match (name, args) {
        ("int2pl", [Int2, Int2]) | ("int2um", [Int2]) => Some(Int2),
        ("int4um" | "int4inc", [Int4]) => Some(Int4),
        ("int8pl", [Int8, Int8]) | ("int8um" | "int8inc", [Int8]) => Some(Int8),
        ("textcat", [Text, Text]) => Some(Text),
        _ => crate::sql::engine::builtin_signatures().iter().find_map(
            |&(oid, _, result, types, _)| {
                (types == args && crate::sql::functions::name_for_oid(oid) == Some(name))
                    .then_some(result)
            },
        ),
    }
}

fn resolve(
    catalog: &Catalog,
    path: SearchPath,
    name: &RelationName,
    args: &[Type],
) -> Result<Option<Type>> {
    if name.catalog_visible() {
        if let Some(result) = builtin_result(&name.name, args) {
            return Ok(Some(result));
        }
        if name.schema.is_some() || path == SearchPath::Empty {
            return Ok(None);
        }
    }
    let schema = catalog.function_schema(name, path)?;
    let Some(id) = catalog.function_oid(&schema, &name.name, args) else {
        return Ok(None);
    };
    let definition = &catalog.routine_registry().definitions[&id];
    let Some(sql) = &definition.sql else {
        return Err(unsupported());
    };
    if sql.setof {
        return Err(unsupported());
    }
    Ok(Some(sql.result))
}

impl Ddl {
    pub(in crate::sql) fn diagnose(&self, catalog: &Catalog, path: SearchPath) -> SqlError {
        self.validate(catalog, path)
            .err()
            .unwrap_or_else(unsupported)
    }

    fn validate(&self, catalog: &Catalog, path: SearchPath) -> Result<()> {
        let support = |name: &RelationName, args: &[Type]| {
            resolve(catalog, path, name, args)?.ok_or_else(|| {
                SqlError::new(
                    "42883",
                    format!("function {} does not exist", signature(catalog, name, args)),
                )
            })
        };
        match self {
            Self::Create {
                name,
                input,
                state,
                transition,
                final_fn,
            } => {
                catalog.function_schema(name, path)?;
                let mut args = vec![*state];
                args.extend(input);
                if support(transition, &args)? != *state {
                    return Err(SqlError::new(
                        "42804",
                        format!(
                            "return type of transition function {transition} is not {}",
                            state.display_name()
                        ),
                    ));
                }
                if let Some(name) = final_fn {
                    support(name, &[*state])?;
                }
                Ok(())
            }
            Self::Drop(name, args) => {
                if resolve(catalog, path, name, args)?.is_some() {
                    return Err(SqlError::new(
                        "42809",
                        format!(
                            "function {} is not an aggregate",
                            signature(catalog, name, args)
                        ),
                    ));
                }
                if name.catalog_visible() && builtin_name(&name.name) {
                    return Err(unsupported());
                }
                let target = if args.is_empty() {
                    format!("{name}(*)")
                } else {
                    signature(catalog, name, args)
                };
                Err(SqlError::new(
                    "42883",
                    format!("aggregate {target} does not exist"),
                ))
            }
        }
    }
}
