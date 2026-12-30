//! Exact catalog signatures shared by aggregate and range DDL.
use super::*;
use crate::sql::{SearchPath, engine::Catalog};

pub(super) fn signature(catalog: &Catalog, name: &RelationName, args: &[Type]) -> String {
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
pub(super) fn builtin_result(name: &str, args: &[Type]) -> Option<Type> {
    use Type::*;
    if let Some(result) = crate::sql::operator::function_result(name, args) {
        return Some(result);
    }
    match (name, args) {
        ("int2pl", [Int2, Int2]) | ("int2um", [Int2]) => Some(Int2),
        ("int4um" | "int4inc", [Int4]) => Some(Int4),
        ("int8pl", [Int8, Int8]) | ("int8um" | "int8inc", [Int8]) => Some(Int8),
        ("textcat", [Text, Text]) => Some(Text),
        ("int4mi", [Int4, Int4]) => Some(Int4),
        ("float4mi", [Float4, Float4]) => Some(Float4),
        ("float8mi" | "float8pl" | "float8mul" | "float8div", [Float8, Float8]) => Some(Float8),
        ("float8eq" | "float8lt" | "float8gt", [Float8, Float8]) => Some(Bool),
        _ => crate::sql::engine::builtin_signatures().iter().find_map(
            |&(oid, _, result, types, _)| {
                (types == args && crate::sql::functions::name_for_oid(oid) == Some(name))
                    .then_some(result)
            },
        ),
    }
}

pub(super) fn resolve(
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
        return Err(SqlError::new(
            "0A000",
            "unsupported support function signature",
        ));
    };
    if sql.setof {
        return Err(SqlError::new(
            "0A000",
            "unsupported support function signature",
        ));
    }
    Ok(Some(sql.result))
}

impl RangeSpec {
    pub(in crate::sql) fn resolve(
        self,
        catalog: &Catalog,
        path: SearchPath,
    ) -> Result<crate::sql::ranges::Definition> {
        use crate::sql::ranges::Definition;
        let Some(name) = self.difference else {
            return Ok(self.definition);
        };
        let subtype = self.definition.subtype();
        let args = [subtype; 2];
        let label = signature(catalog, &name, &args);
        match resolve(catalog, path, &name, &args)? {
            None => {
                return Err(SqlError::new(
                    "42883",
                    format!("function {label} does not exist"),
                ));
            }
            Some(Type::Float8) => {}
            Some(_) => {
                return Err(SqlError::new(
                    "42P17",
                    format!(
                        "range subtype diff function {label} must return type double precision"
                    ),
                ));
            }
        }
        if name.catalog_visible() && name.name == "float8mi" && subtype == Type::Float8 {
            return Ok(Definition::Float8Diff);
        }
        if !(name.catalog_visible() && builtin_result(&name.name, &args).is_some()) {
            let schema = catalog.function_schema(&name, path)?;
            if let Some(id) = catalog.function_oid(&schema, &name.name, &args) {
                if catalog.routine_registry().definitions[&id]
                    .sql
                    .as_ref()
                    .is_some_and(|sql| sql.volatility != b'i')
                {
                    return Err(SqlError::new(
                        "42P17",
                        format!("range subtype diff function {label} must be immutable"),
                    ));
                }
            }
        }
        Err(SqlError::new(
            "0A000",
            "unsupported subtype difference function",
        ))
    }
}
