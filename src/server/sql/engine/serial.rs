use super::*;
use crate::sql::parser::ExprKind;

pub(in super::super) fn needs_expansion(statement: &Statement) -> bool {
    matches!(statement, Statement::Create(_, _, _, options) if !options.serial.is_empty() || !options.references.is_empty() || options.primary.is_some() || options.like.iter().any(|c|c.indexes || c.comments || c.identity || c.statistics))
}

fn sequence_name(catalog: &Catalog, table: &str, column: &str) -> Result<RelationName> {
    for index in 0..=catalog.relation_oids.len() {
        let suffix = if index == 0 {
            "seq".into()
        } else {
            format!("seq{index}")
        };
        let name = generated_object_name(table, column, &suffix);
        if !catalog.relation_oids.contains_key(&name) {
            return Ok(RelationName::new(Some("public".into()), name));
        }
    }
    Err(limit("serial sequence name search exhausted"))
}

// Use the same DDL paths as explicit sequences, defaults, ownership and keys.
// Only publish the group after all steps, including key validation, succeed.
pub(in super::super) fn expand(
    statement: Statement,
    catalog: &mut Catalog,
    path: crate::sql::SearchPath,
    mut execute: impl FnMut(Statement, &mut Catalog) -> Result<Output>,
) -> Result<Output> {
    let Statement::Create(name, columns, checks, mut options) = statement else {
        unreachable!("expected CREATE TABLE")
    };
    require_writable(&name)?;
    let extras = table_like::extras(catalog, &name, &mut options, path)?;
    let mut staged = catalog.clone();
    let mut owners = Vec::new();
    for (column, sequence_options) in std::mem::take(&mut options.serial) {
        let sequence = sequence_name(&staged, &name.name, &column)?;
        execute(
            Statement::CreateSequence(sequence.clone(), sequence_options),
            &mut staged,
        )?;
        let oid = staged.relation_oids[&sequence.name];
        let arg = Expr {
            kind: ExprKind::Literal(Value::Relation(oid), Type::Regclass),
            position: 1,
        };
        options.sequences.insert(
            column.clone(),
            Expr {
                kind: ExprKind::Call("nextval".into(), vec![arg]),
                position: 1,
            },
        );
        owners.push((sequence, column));
    }
    let references = std::mem::take(&mut options.references);
    let primary = options.primary.take();
    let deferred = options.deferred_primary;
    let output = execute(
        Statement::Create(name.clone(), columns, checks, options),
        &mut staged,
    )?;
    for (sequence, column) in owners {
        execute(
            Statement::AlterSequenceOwner(sequence, Some((name.clone(), column))),
            &mut staged,
        )?;
    }
    if let Some(column) = primary {
        execute(
            Statement::AddPrimaryKey(name.clone(), None, vec![column], false),
            &mut staged,
        )?;
        if deferred {
            let definition = staged
                .tables
                .get_mut(&name.name)
                .and_then(|t| t.primary_key.as_mut())
                .ok_or_else(|| limit("missing newly created primary key"))?;
            definition.deferred = true;
        }
    }
    for (i, step) in extras.steps.into_iter().enumerate() {
        let next = staged.next_relation_oid.unwrap_or_default();
        execute(step, &mut staged)?;
        if let Some(comment) = extras.index_comments.get(&i) {
            let index = staged.tables[&name.name]
                .index_names()
                .find(|key| u64::from(staged.relation_oids[*key]) >= next)
                .ok_or_else(|| limit("missing new LIKE index identity"))?
                .to_string();
            execute(
                Statement::CommentIndex(
                    RelationName::new(name.schema.clone(), index),
                    Some(comment.clone()),
                ),
                &mut staged,
            )?;
        }
    }
    for reference in references {
        let step = foreign_key::inline(&name, reference);
        execute(step, &mut staged)?;
    }
    *catalog = staged;
    Ok(output)
}

#[test]
fn failed_table_does_not_publish_serial_sequence() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    let before = serde_json::to_value(&catalog).unwrap();
    assert!(run("CREATE TABLE t (i serial, i int)", &mut catalog).is_err());
    assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
    run("CREATE TABLE t (i serial PRIMARY KEY)", &mut catalog).unwrap();
    assert!(catalog.relation_oids.contains_key("t_i_seq"));
    run("DROP TABLE t", &mut catalog).unwrap();
    assert!(!catalog.relation_oids.contains_key("t_i_seq"));
}
