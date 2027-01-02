use super::*;
use crate::sql::{domains::Domain, routines::DdlAction};

// Statistics arrays are stored using the base element type. Run the input
// constraint on each supplied value, never on an older, retained slot.
pub(super) fn check(
    catalog: &Catalog,
    owner: &str,
    column: &Column,
    values: &[Value],
    notices: &mut Vec<SqlError>,
    context: EvaluationContext,
) -> Result<()> {
    let Type::Domain(domain @ Domain::UserUuid(id)) = column.ty else {
        return Ok(());
    };
    let registry = catalog.enum_types();
    let routines = catalog.routine_registry();
    let definition = registry
        .definitions
        .get(&id)
        .ok_or_else(|| limit("missing statistics domain"))?;
    let Some(oid) = definition.uuid_check else {
        return Ok(());
    };
    let function = routines
        .definitions
        .get(&oid)
        .ok_or_else(|| limit("missing domain check function"))?;
    let Some(block) = function.ddl_block()? else {
        let context = EvaluationContext {
            enums: Some(registry),
            routines: Some(routines),
            ..context
        };
        for value in values {
            domain.check_function(value, context)?;
        }
        return Ok(());
    };
    if values.is_empty() {
        return Ok(());
    }
    // DDL here is restricted to operations against the active relation or
    // its own domain. Both must abort the import. Never publish a partially
    // changed descriptor, even when a caller catches the error.
    let unsupported = || SqlError::new("0A000", "unsupported statistics input DDL target");
    if context.role_oid.is_some_and(|role| role != 10)
        || context.restricted
        || catalog.temporary.is_some()
    {
        return Err(unsupported());
    }
    let target = &block.target;
    match block.action {
        DdlAction::Perform | DdlAction::DropIndex { .. } => Err(unsupported()),
        DdlAction::AlterColumnType => {
            let schema = target.schema.as_deref().unwrap_or("public");
            if target.schema.is_none() && context.search_path != crate::sql::SearchPath::Public {
                return Err(unsupported());
            }
            let key = catalog
                .schema_relation(schema, &target.name)
                .map_err(|e| block.with_context(e))?;
            if key != owner || scoped::unpack(&target.name).is_some() {
                return Err(unsupported());
            }
            block.statement().map_err(|e| block.with_context(e))?;
            Err(block.with_context(SqlError::new("55006", format!(
                r#"cannot ALTER TABLE "{}" because it is being used by active queries in this session"#,target.name
            ))))
        }
        DdlAction::DropDomain { cascade } => {
            if registry.resolve(target.schema.as_deref(), &target.name) != Some(id) {
                return Err(unsupported());
            }
            let mut staged = catalog.clone();
            let mut emitted = Vec::new();
            staged
                .drop_domain(target.clone(), context.search_path, cascade, &mut emitted)
                .map_err(|e| block.with_context(e))?;
            notices.extend(emitted.into_iter().map(|n| block.with_context(n)));
            if !block.result {
                return Err(crate::sql::domains::registered_violation(definition));
            }
            if !staged
                .tables
                .get(owner)
                .is_some_and(|t| t.columns.iter().any(|c| c.name == column.name))
            {
                return Err(SqlError::new(
                    "42703",
                    format!(
                        r#"could not restore statistics for column "{}": it was dropped during the import"#,
                        column.name
                    ),
                ));
            }
            Err(unsupported())
        }
    }
}
