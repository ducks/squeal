use super::*;
use crate::sql::{parser::function::Dynamic, settings::SettingsCommand};
use std::sync::Mutex;

pub(crate) struct Frame<'a> {
    pub catalog: &'a Catalog,
    pub local: Option<&'a Catalog>,
    pub changes: &'a Mutex<[Option<bool>; 2]>,
}

pub(in crate::sql) fn changes(
    changes: Mutex<[Option<bool>; 2]>,
) -> impl Iterator<Item = SettingsCommand> {
    ["enable_seqscan", "enable_bitmapscan"]
        .into_iter()
        .zip(changes.into_inner().unwrap())
        .filter_map(|(name, value)| {
            Some(SettingsCommand::Set {
                local: false,
                name: name.into(),
                value: Some(if value? { "on" } else { "off" }.into()),
            })
        })
}

pub(super) fn execute(
    body: &Dynamic,
    value: Value,
    mut context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let unsupported = || {
        SqlError::new(
            "0A000",
            "dynamic query requires a standalone read-only SELECT",
        )
    };
    let Some(frame) = context.dynamic.take() else {
        return Err(unsupported());
    };
    if context.restricted || context.role_oid.is_some() {
        return Err(unsupported());
    }
    let Value::Text(sql) = value else {
        return Err(SqlError::new(
            "22004",
            "query string argument of EXECUTE is null",
        ));
    };
    let mut changes = frame.changes.lock().unwrap();
    for (setting, value) in changes.iter_mut().zip(body.scans) {
        if value.is_some() {
            *setting = value;
        }
    }
    context.scans.seqscan = changes[0].unwrap_or(context.scans.seqscan);
    context.scans.bitmapscan = changes[1].unwrap_or(context.scans.bitmapscan);
    drop(changes);
    let sql = format!("{}{sql}", body.prefix);
    let (query, analyze) = match crate::sql::parser::parse_with_path(
        &sql,
        Some(frame.catalog.enum_types()),
        context.search_path,
    )? {
        Statement::Select(query) => (query, false),
        Statement::Explain(query, false, crate::sql::parser::ExplainMode::AnalyzeJson) => {
            (query, true)
        }
        _ => return Err(unsupported()),
    };
    if !query.unions.is_empty() || !query.memberships.is_empty() {
        return Err(unsupported());
    }
    let catalog = match query.sources.as_slice() {
        [] => frame.catalog,
        [Source::Table(name, _)] => frame
            .local
            .filter(|t| name.schema.is_none() && t.contains_table(&name.name))
            .unwrap_or(frame.catalog),
        _ => return Err(unsupported()),
    };
    let plan = prepare_select_with_parameters_with_context(query, catalog, &[], context.into())?;
    if analyze && body.result == Type::Json {
        return Ok(table_plan::Plan::build(&plan, context.scans)
            .ok_or_else(explain::unsupported)?
            .analyze_json(&plan, context)?
            .rows);
    }
    if analyze || !matches!(plan.describe().as_slice(),[c] if c.ty==body.result) {
        return Err(SqlError::new(
            "42804",
            "structure of query does not match function result type",
        ));
    }
    Ok(plan.execute_with_context(&[], context)?.rows)
}

impl std::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame").finish_non_exhaustive()
    }
}
