use super::*;
use crate::sql::parser::{Expr, ExprKind, Item, Select};
use crate::sql::{Catalog, Column};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation {
    Next,
    Current,
    Last,
    Set,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub operation: Operation,
    pub identity: Option<u64>,
    pub value: Option<i64>,
    pub called: bool,
    pub null: bool,
    label: String,
}

pub fn function(name: &str) -> Option<Operation> {
    match name {
        "nextval" => Some(Operation::Next),
        "currval" => Some(Operation::Current),
        "lastval" => Some(Operation::Last),
        "setval" => Some(Operation::Set),
        _ => None,
    }
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "sequence functions currently require one standalone SELECT call with literal arguments and no clauses",
    )
}

fn number(expr: &Expr) -> Result<Option<i64>> {
    match &expr.kind {
        ExprKind::Literal(Value::Integer(value), Type::Int4 | Type::Int8) => Ok(Some(*value)),
        ExprKind::Literal(Value::Null, _) => Ok(None),
        ExprKind::UnaryPlus(inner) => number(inner),
        ExprKind::UnaryMinus(inner) => number(inner)?
            .map(|value| {
                value
                    .checked_neg()
                    .ok_or_else(|| SqlError::new("22003", "bigint out of range"))
            })
            .transpose(),
        _ => Err(unsupported()),
    }
}

impl Call {
    pub fn prepare(
        select: &Select,
        catalog: &Catalog,
        path: crate::sql::SearchPath,
    ) -> Result<Option<Self>> {
        let [
            Item::Expr(
                Expr {
                    kind: ExprKind::Call(name, args),
                    ..
                },
                alias,
            ),
        ] = select.items.as_slice()
        else {
            return Ok(None);
        };
        let Some(operation) = function(name) else {
            return Ok(None);
        };
        if select.distinct
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || !select.sources.is_empty()
            || select.filter.is_some()
            || select.having.is_some()
            || !select.group_by.is_empty()
            || !select.order.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
        {
            return Err(unsupported());
        }
        let valid_count = match operation {
            Operation::Last => args.is_empty(),
            Operation::Set => matches!(args.len(), 2 | 3),
            _ => args.len() == 1,
        };
        if !valid_count {
            return Err(unsupported());
        }
        let mut null = false;
        let identity = if operation == Operation::Last {
            None
        } else {
            match &args[0].kind {
                ExprKind::Literal(Value::Null, _) => {
                    null = true;
                    None
                }
                ExprKind::Literal(Value::Text(name), Type::Unknown) => Some(
                    catalog
                        .sequence_id_with_path(
                            &crate::sql::parser::parse_relation_name(name)?,
                            path,
                        )
                        .map_err(|error| {
                            if error.code == "42P01" {
                                error.at(args[0].position)
                            } else {
                                error
                            }
                        })?,
                ),
                ExprKind::Literal(Value::Relation(oid), Type::Regclass) => {
                    Some(catalog.sequence_id_for_oid(*oid)?)
                }
                ExprKind::Cast(inner, Type::Regclass, ..) => {
                    let ExprKind::Literal(value, source) = &inner.kind else {
                        return Err(unsupported());
                    };
                    if !matches!(
                        source,
                        Type::Unknown
                            | Type::Regclass
                            | Type::Int2
                            | Type::Int4
                            | Type::Int8
                            | Type::Oid
                    ) {
                        return Err(unsupported());
                    }
                    let value = super::super::regclass::cast(
                        value.clone(),
                        *source,
                        Type::Regclass,
                        true,
                        EvaluationContext {
                            search_path: path,
                            ..Default::default()
                        }
                        .with_relations(&catalog.relation_names()),
                    )
                    .map_err(|error| error.at(inner.position))?;
                    match value {
                        Value::Null => {
                            null = true;
                            None
                        }
                        Value::Relation(oid) => Some(catalog.sequence_id_for_oid(oid)?),
                        _ => return Err(unsupported()),
                    }
                }
                _ => return Err(unsupported()),
            }
        };
        let mut value = None;
        let mut called = true;
        if operation == Operation::Set {
            value = number(&args[1])?;
            if value.is_none() {
                null = true;
            }
            if let Some(arg) = args.get(2) {
                match &arg.kind {
                    ExprKind::Literal(Value::Bool(flag), Type::Bool) => called = *flag,
                    ExprKind::Literal(Value::Null, _) => null = true,
                    _ => return Err(unsupported()),
                }
            }
        }
        Ok(Some(Self {
            operation,
            identity,
            value,
            called,
            null,
            label: alias
                .clone()
                .unwrap_or_else(|| name.rsplit('.').next().unwrap_or(name).into()),
        }))
    }

    pub fn validate(&self, catalog: &Catalog) -> Result<()> {
        if self
            .identity
            .is_some_and(|id| catalog.sequence(id).is_none())
        {
            return Err(SqlError::new(
                "0A000",
                "prepared sequence target no longer exists; prepare the statement again",
            ));
        }
        Ok(())
    }

    pub fn columns(&self) -> Vec<Column> {
        vec![Column {
            qualifier: None,
            name: self.label.clone(),
            ty: Type::Int8,
        }]
    }
}
