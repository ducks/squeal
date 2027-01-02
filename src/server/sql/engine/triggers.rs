use super::super::{SearchPath, parser::TriggerWhen, plpgsql::Action};
use super::*;

const MAX_TRIGGERS: usize = 128;
// pg_proc.dat, PostgreSQL 18.7.
const SUPPRESS_REDUNDANT: u32 = 1291;

fn valid_function(catalog: &Catalog, table: &Table, trigger: &Definition) -> bool {
    if trigger.function == SUPPRESS_REDUNDANT {
        // Value equality is representation equality for these types. Numeric
        // scale and alternate floating point encodings would need byte images.
        return matches!(
            trigger.when,
            TriggerWhen::Events {
                insert: false,
                update: true,
                delete: false,
                after: false
            }
        ) && table.columns.iter().all(|c| {
            matches!(
                c.ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Bool
                    | Type::Text
                    | Type::Varchar(_)
                    | Type::Bytea
                    | Type::Uuid
                    | Type::Date
            )
        });
    }
    catalog
        .routines
        .definitions
        .get(&trigger.function)
        .is_some_and(|d| d.sql.is_none() && !d.event)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    name: String,
    update_column: String,
    when: TriggerWhen,
    pub(super) function: u32,
}

impl Definition {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + self.update_column.len()
            + match &self.when {
                TriggerWhen::Events { .. } | TriggerWhen::AfterInsertStatement => 0,
                TriggerWhen::AfterUpdateStatement(name) => name.len(),
                TriggerWhen::Truncate { args, .. } => {
                    args.iter().map(|a| a.len() + size_of::<String>()).sum()
                }
                TriggerWhen::NotNull(name) => name.len(),
                TriggerWhen::AnyInt(name, values) => {
                    name.len() + std::mem::size_of_val(values.as_slice())
                }
            }
    }

    fn field(&self, table: &Table) -> Result<usize> {
        let (name, values) = match &self.when {
            TriggerWhen::AfterInsertStatement
            | TriggerWhen::AfterUpdateStatement(_)
            | TriggerWhen::Events { .. }
            | TriggerWhen::Truncate { .. } => {
                return Err(limit("trigger has no field"));
            }
            TriggerWhen::NotNull(name) => (name, None),
            TriggerWhen::AnyInt(name, values) => (name, Some(values)),
        };
        let pos = table
            .columns
            .iter()
            .position(|c| c.name == *name)
            .ok_or_else(|| SqlError::new("42703", format!("column new.{name} does not exist")))?;
        if let Some(values) = values {
            if !(1..=128).contains(&values.len()) {
                return Err(limit("invalid trigger array length"));
            }
            if !matches!(table.columns[pos].ty, Type::Int2 | Type::Int4 | Type::Int8) {
                return Err(SqlError::new(
                    "42883",
                    "trigger array comparison requires an integer column",
                ));
            }
        }
        Ok(pos)
    }
}

pub(super) fn validate(catalog: &Catalog, table: &Table) -> Result<()> {
    if table.triggers.len() > MAX_TRIGGERS {
        return Err(limit("too many triggers on table"));
    }
    let mut previous = None;
    for trigger in &table.triggers {
        if trigger.name.is_empty()
            || trigger.name.contains('\0')
            || previous.is_some_and(|name| name >= &trigger.name)
            || !valid_function(catalog, table, trigger)
        {
            return Err(limit("invalid stored trigger identity or order"));
        }
        if matches!(&trigger.when, TriggerWhen::AfterUpdateStatement(name) if name.is_empty() || name.contains('\0'))
        {
            return Err(limit("invalid transition relation name"));
        }
        if matches!(
            trigger.when,
            TriggerWhen::AfterInsertStatement | TriggerWhen::AfterUpdateStatement(_)
        ) {
            if !trigger.update_column.is_empty() {
                return Err(limit("invalid statement trigger column"));
            }
            previous = Some(&trigger.name);
            continue;
        }
        if let TriggerWhen::Truncate { args, .. } = &trigger.when {
            if !trigger.update_column.is_empty()
                || args.len() > 128
                || args.iter().any(|a| a.contains('\0'))
            {
                return Err(limit("invalid truncate trigger arguments"));
            }
            previous = Some(&trigger.name);
            continue;
        }
        if let TriggerWhen::Events {
            insert,
            update,
            delete,
            ..
        } = trigger.when
        {
            if !(insert || update || delete) || !trigger.update_column.is_empty() {
                return Err(limit("invalid trigger events"));
            }
            previous = Some(&trigger.name);
            continue;
        }
        if !table
            .columns
            .iter()
            .any(|c| c.name == trigger.update_column)
        {
            return Err(SqlError::new(
                "42703",
                format!("column \"{}\" does not exist", trigger.update_column),
            ));
        }
        trigger.field(table)?;
        previous = Some(&trigger.name);
    }
    Ok(())
}

pub(super) fn create(
    catalog: &mut Catalog,
    name: String,
    relation: RelationName,
    update_column: String,
    when: TriggerWhen,
    function: RelationName,
    path: SearchPath,
) -> Result<()> {
    require_writable_with_path(&relation, path, "relation")?;
    let target = table_with_path(catalog, &relation, path)?;
    target.reject_virtual()?;
    let pos = match target.triggers.binary_search_by(|t| t.name.cmp(&name)) {
        Ok(_) => {
            return Err(SqlError::new(
                "42710",
                format!(
                    "trigger \"{name}\" for relation \"{}\" already exists",
                    relation.name
                ),
            ));
        }
        Err(pos) => pos,
    };
    let oid = if function.catalog_visible() && function.name == "suppress_redundant_updates_trigger"
    {
        SUPPRESS_REDUNDANT
    } else {
        let schema = catalog.function_schema(&function, path)?;
        catalog
            .routines
            .resolve_signature(&schema, &function.name, &[])
            .filter(|id| {
                catalog.routines.definitions[id].sql.is_none()
                    && !catalog.routines.definitions[id].event
            })
            .ok_or_else(|| {
                SqlError::new("42883", format!("function {function}() does not exist"))
            })?
    };
    let mut candidate = catalog.clone();
    let table = candidate
        .tables
        .get_mut(&relation.name)
        .ok_or_else(|| SqlError::new("42809", "trigger target must be a table"))?;
    table.triggers.insert(
        pos,
        Definition {
            name,
            update_column,
            when,
            function: oid,
        },
    );
    if oid == SUPPRESS_REDUNDANT && !valid_function(catalog, table, &table.triggers[pos]) {
        return Err(SqlError::new(
            "0A000",
            "unsupported event or row type for redundant update trigger",
        ));
    }
    candidate.column_catalogs = Default::default();
    candidate.validate()?;
    *catalog = candidate;
    Ok(())
}

pub(super) fn drop_trigger(
    catalog: &mut Catalog,
    name: String,
    relation: RelationName,
    path: SearchPath,
) -> Result<()> {
    require_writable_with_path(&relation, path, "relation")?;
    let table = catalog
        .tables
        .get_mut(&relation.name)
        .ok_or_else(|| SqlError::new("42P01", format!("relation \"{relation}\" does not exist")))?;
    let pos = table
        .triggers
        .binary_search_by(|t| t.name.cmp(&name))
        .map_err(|_| {
            SqlError::new(
                "42704",
                format!(
                    "trigger \"{name}\" for table \"{}\" does not exist",
                    relation.name
                ),
            )
        })?;
    table.triggers.remove(pos);
    catalog.column_catalogs = Default::default();
    Ok(())
}

pub(super) fn truncate(
    catalog: &mut Catalog,
    table: &str,
    after: bool,
    context: EvaluationContext<'_>,
) -> Result<()> {
    for trigger in catalog.tables[table].triggers.clone() {
        if let TriggerWhen::Truncate {
            after: timing,
            args,
        } = trigger.when
        {
            if timing != after {
                continue;
            }
            let body = &catalog.routines.definitions[&trigger.function].body;
            crate::sql::plpgsql::Program::compile(body)?.invoke_truncate(
                catalog,
                context,
                table,
                &trigger.name,
                after,
                args,
            )?;
        }
    }
    Ok(())
}

pub(super) fn has_after(table: &Table) -> bool {
    table
        .triggers
        .iter()
        .any(|t| matches!(t.when, TriggerWhen::Events { after: true, .. }))
}

pub(super) struct Update<'a> {
    pub old: &'a [Value],
    pub assignments: &'a [(usize, Bound)],
}

pub(super) fn retain(
    catalog: &Catalog,
    table: &Table,
    row: &mut [Value],
    context: EvaluationContext<'_>,
    updated: Option<Update<'_>>,
    operation: &str,
    after: bool,
) -> Result<bool> {
    for trigger in &table.triggers {
        if matches!(
            trigger.when,
            TriggerWhen::Truncate { .. }
                | TriggerWhen::AfterInsertStatement
                | TriggerWhen::AfterUpdateStatement(_)
        ) {
            continue;
        }
        if let TriggerWhen::Events {
            insert,
            update,
            delete,
            after: timing,
        } = trigger.when
        {
            if timing != after
                || !match operation {
                    "DELETE" => delete,
                    "UPDATE" => update,
                    _ => insert,
                }
            {
                continue;
            }
            if trigger.function == SUPPRESS_REDUNDANT {
                let original = updated
                    .as_ref()
                    .ok_or_else(|| limit("missing original update row"))?;
                if original.old == row {
                    return Ok(false);
                }
                continue;
            }
            let action = catalog.routines.invoke(
                trigger.function,
                &table.columns,
                row,
                context,
                operation,
                after,
            )?;
            if !after {
                match (operation, action) {
                    ("DELETE", Action::Old) => (),
                    ("DELETE", _) | (_, Action::Skip) | ("INSERT", Action::Old) => {
                        return Ok(false);
                    }
                    (_, Action::Old) => {
                        return Err(SqlError::new(
                            "0A000",
                            "returning OLD from a before update trigger is not supported",
                        ));
                    }
                    _ => (),
                }
            }
            continue;
        }
        if after || operation == "DELETE" {
            continue;
        }
        if updated.as_ref().is_some_and(|update| {
            !update
                .assignments
                .iter()
                .any(|(i, _)| table.columns[*i].name == trigger.update_column)
        }) {
            continue;
        }
        let value = &row[trigger.field(table)?];
        let fires = match (&trigger.when, value) {
            (_, Value::Null) => false,
            (TriggerWhen::NotNull(_), _) => true,
            (TriggerWhen::AnyInt(_, values), Value::Integer(v)) => {
                values.iter().any(|i| i64::from(*i) == *v)
            }
            _ => return Err(limit("invalid trigger field type")),
        };
        if fires
            && catalog.routines.invoke(
                trigger.function,
                &table.columns,
                row,
                context,
                operation,
                after,
            )? != Action::Keep
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn has_transition(table: &Table) -> bool {
    table
        .triggers
        .iter()
        .any(|t| matches!(t.when, TriggerWhen::AfterUpdateStatement(_)))
}

pub(super) fn only_transitions(table: &Table) -> bool {
    table
        .triggers
        .iter()
        .all(|t| matches!(t.when, TriggerWhen::AfterUpdateStatement(_)))
}

pub(super) fn after_update(
    catalog: &Catalog,
    name: &str,
    rows: &[Vec<Value>],
    context: EvaluationContext,
) -> Result<()> {
    use crate::sql::parser::Source;
    let target = &catalog.tables[name];
    for trigger in &target.triggers {
        let TriggerWhen::AfterUpdateStatement(transition) = &trigger.when else {
            continue;
        };
        let function = &catalog.routines.definitions[&trigger.function];
        let program = crate::sql::plpgsql::Program::compile(&function.body)?;
        program.invoke_statement(context, |mut select| {
            if let [Source::Table(table, alias)] = select.sources.as_mut_slice() {
                if table.schema.is_none() && table.name == *transition {
                    select.sources[0] =
                        Source::Working(alias.take().unwrap_or_else(|| transition.clone()));
                }
            }
            let plan = prepare_select_with_parameters_with_context(
                select,
                catalog,
                &[],
                BindingContext {
                    working_columns: &target.columns,
                    ..context.into()
                },
            )?;
            plan.execute_with_context(
                &[],
                EvaluationContext {
                    working_rows: Some(rows),
                    ..context
                },
            )
        })?;
    }
    Ok(())
}

pub(super) fn has_statement(table: &Table) -> bool {
    table
        .triggers
        .iter()
        .any(|t| matches!(t.when, TriggerWhen::AfterInsertStatement))
}

pub(super) fn progress_view(rows: Vec<Vec<Value>>) -> Table {
    column_catalogs::relation(
        "pg_stat_progress_copy",
        &[
            ("pid", Type::Int4),
            ("datid", Type::Oid),
            ("datname", Type::Name),
            ("relid", Type::Oid),
            ("command", Type::Text),
            ("type", Type::Text),
            ("bytes_processed", Type::Int8),
            ("bytes_total", Type::Int8),
            ("tuples_processed", Type::Int8),
            ("tuples_excluded", Type::Int8),
            ("tuples_skipped", Type::Int8),
        ],
        rows,
    )
}

impl Catalog {
    // PostgreSQL holds the first backend activity snapshot until transaction end.
    pub(crate) fn with_copy_progress(
        &self,
        select: &crate::sql::parser::Select,
        context: EvaluationContext,
        rows: &[Vec<Value>],
    ) -> Option<Self> {
        if !select.sources.iter().any(|source| matches!(source, crate::sql::parser::Source::Table(n, _) if n.catalog_visible() && n.name == "pg_stat_progress_copy")) {
            return None;
        }
        let visible = context.txid.map_or(rows, |tx| {
            tx.copy_progress.get_or_init(|| rows.to_vec()).as_slice()
        });
        let mut snapshot = self.clone();
        snapshot
            .column_catalogs
            .retain("pg_stat_progress_copy", &progress_view(visible.to_vec()));
        Some(snapshot)
    }
}

pub(super) fn after_statement(
    catalog: &Catalog,
    name: &str,
    progress: Option<(crate::sql::copy_input::CopyProgress, usize)>,
    context: EvaluationContext,
) -> Result<()> {
    let rows = progress
        .into_iter()
        .map(|(p, count)| {
            vec![
                Value::Integer(context.backend_pid.into()),
                Value::Integer(catalog.database_oid.into()),
                Value::Text(catalog.database_name.clone()),
                Value::Integer(catalog.relation_oids[name].into()),
                Value::Text("COPY FROM".into()),
                Value::Text(if p.file { "FILE" } else { "PIPE" }.into()),
                Value::Integer(p.bytes as i64),
                Value::Integer(p.total as i64),
                Value::Integer(count as i64),
                Value::Integer(p.excluded as i64),
                Value::Integer(p.skipped as i64),
            ]
        })
        .collect::<Vec<_>>();
    for trigger in &catalog.tables[name].triggers {
        if !matches!(trigger.when, TriggerWhen::AfterInsertStatement) {
            continue;
        }
        let function = &catalog.routines.definitions[&trigger.function];
        let program = crate::sql::plpgsql::Program::compile(&function.body)?;
        program.invoke_statement(context, |select| {
            let snapshot = catalog.with_copy_progress(&select, context, &rows);
            let plan = prepare_select_with_parameters_with_context(
                select,
                snapshot.as_ref().unwrap_or(catalog),
                &[],
                context.into(),
            )?;
            plan.execute_with_context(&[], context)
        })?;
    }
    Ok(())
}

pub(in crate::sql) fn definition(
    oid: u32,
    pretty: bool,
    context: EvaluationContext,
) -> Result<Value> {
    use crate::sql::regclass::quote;
    let unavailable = || SqlError::new("0A000", "unsupported trigger definition");
    let catalog = context.resolver.ok_or_else(unavailable)?.0;
    // Use the same dense OID order as the pg_trigger projection.
    let Some(mut index) = oid.checked_sub(16384).map(|id| id as usize) else {
        return Ok(Value::Null);
    };
    for (name, table) in &catalog.tables {
        let Some(trigger) = table.triggers.get(index) else {
            index -= table.triggers.len();
            continue;
        };
        let (after, events, level) = match &trigger.when {
            TriggerWhen::Events {
                after,
                insert,
                update,
                delete,
            } => {
                let mut events = Vec::new();
                if *insert {
                    events.push("INSERT".to_owned())
                }
                if *delete {
                    events.push("DELETE".to_owned())
                }
                if *update {
                    events.push(if trigger.update_column.is_empty() {
                        "UPDATE".into()
                    } else {
                        format!("UPDATE OF {}", quote(&trigger.update_column))
                    })
                }
                (*after, events.join(" OR "), "ROW")
            }
            TriggerWhen::AfterInsertStatement => (true, "INSERT".into(), "STATEMENT"),
            _ => return Err(unavailable()),
        };
        let timing = if after { "AFTER" } else { "BEFORE" };
        if crate::sql::relation::unqualified(name) != name {
            return Err(unavailable());
        }
        let visible = context.search_path.public_visible(None);
        let target = if pretty && visible {
            quote(name)
        } else {
            format!("public.{}", quote(name))
        };
        let function = if trigger.function == SUPPRESS_REDUNDANT {
            "suppress_redundant_updates_trigger".into()
        } else {
            let func = &catalog.routines.definitions[&trigger.function];
            if visible && func.schema == "public" {
                quote(&func.name)
            } else {
                format!("{}.{}", quote(&func.schema), quote(&func.name))
            }
        };
        return Ok(Value::Text(format!(
            "CREATE TRIGGER {} {timing} {events} ON {target} FOR EACH {level} EXECUTE FUNCTION {function}()",
            quote(&trigger.name)
        )));
    }
    Ok(Value::Null)
}

pub(super) fn catalog(catalog: &Catalog) -> Result<Table> {
    use crate::sql::discovery::Kind::Int2Vector;
    use Type::{Name, Oid};
    use Value::{Integer as I, Text as S};
    let mut rows = vec![];
    let mut bytes = 0;
    for (name, table) in &catalog.tables {
        for trigger in &table.triggers {
            let attrs = table
                .columns
                .iter()
                .position(|col| col.name == trigger.update_column)
                .map_or_else(String::new, |i| (i + 1).to_string());
            let oid = 16384 + rows.len() as i64;
            column_catalogs::append(
                &mut rows,
                &mut bytes,
                vec![
                    I(oid),
                    I(catalog.relation_oids[name].into()),
                    I(0),
                    S(trigger.name.clone()),
                    I(trigger.function.into()),
                    I(0),
                    I(0),
                    I(0),
                    Value::Byte(b'O'),
                    Value::Bool(false),
                    Value::Scalar(Int2Vector, attrs),
                ],
            )?;
        }
    }
    Ok(column_catalogs::relation(
        "pg_trigger",
        &[
            ("oid", Oid),
            ("tgrelid", Oid),
            ("tgparentid", Oid),
            ("tgname", Name),
            ("tgfoid", Oid),
            ("tgconstrrelid", Oid),
            ("tgconstrindid", Oid),
            ("tgconstraint", Oid),
            ("tgenabled", Type::Char),
            ("tgisinternal", Type::Bool),
            ("tgattr", Type::Scalar(Int2Vector)),
        ],
        rows,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn recovery_rejects_invalid_attachments_without_replaying_old_rows() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE t (a int, b text)",
            "INSERT INTO t VALUES (1,'old')",
            "CREATE FUNCTION f() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NULL; END$$",
            "CREATE TRIGGER x BEFORE INSERT OR UPDATE OF b ON t FOR EACH ROW WHEN (new.a = ANY (ARRAY[1])) EXECUTE FUNCTION f()",
            "CREATE TRIGGER y BEFORE INSERT OR UPDATE OF a ON t FOR EACH ROW WHEN (new.b IS NOT NULL) EXECUTE FUNCTION f()",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let snapshot = serde_json::to_vec(&catalog).unwrap();
        let mut recovered: Catalog = serde_json::from_slice(&snapshot).unwrap();
        recovered.validate().unwrap();
        run(
            "INSERT INTO t VALUES (1,NULL),(2,'skip'),(3,NULL)",
            &mut recovered,
        )
        .unwrap();
        assert_eq!(recovered.tables["t"].rows.len(), 2);
        for i in 0..8 {
            let mut bad = catalog.clone();
            let items = &mut bad.tables.get_mut("t").unwrap().triggers;
            match i {
                0 => items[0].function = 0,
                1 => items[0].update_column = "missing".into(),
                2 => items[0].when = TriggerWhen::NotNull("missing".into()),
                3 => items[0].when = TriggerWhen::AnyInt("b".into(), vec![1]),
                4 => items[0].when = TriggerWhen::AnyInt("a".into(), vec![]),
                5 => items[0].when = TriggerWhen::AnyInt("a".into(), vec![1; 129]),
                6 => items[0].name = "y".into(),
                _ => items.reverse(),
            }
            assert!(bad.validate().is_err(), "case {i}");
        }
    }
}
