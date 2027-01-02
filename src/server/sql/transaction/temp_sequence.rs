use super::*;
use crate::sql::{
    SearchPath, Value,
    parser::{self, ExprKind, Item, Select},
};

impl Session {
    pub(super) fn local_sequence_call(
        &self,
        select: &Select,
    ) -> Result<Option<SequenceCall>, SqlError> {
        let Some(local) = self.local_catalog() else {
            return Ok(None);
        };
        let [Item::Expr(expr, _)] = select.items.as_slice() else {
            return Ok(None);
        };
        let ExprKind::Call(name, args) = &expr.kind else {
            return Ok(None);
        };
        if crate::sql::sequence::call::function(name).is_none() {
            return Ok(None);
        }
        let Some(argument) = args.first() else {
            return Ok(None);
        };
        let inner = match &argument.kind {
            ExprKind::Cast(inner, crate::sql::Type::Regclass, ..) => inner,
            _ => argument,
        };
        let ExprKind::Literal(Value::Text(s), _) = &inner.kind else {
            return Ok(None);
        };
        let name = parser::parse_relation_name(s)?;
        if name.schema.as_deref() == Some("pg_temp") {
            let mut query = select.clone();
            let [Item::Expr(expr, _)] = query.items.as_mut_slice() else {
                unreachable!()
            };
            let ExprKind::Call(_, args) = &mut expr.kind else {
                unreachable!()
            };
            args[0].kind = ExprKind::Literal(
                Value::Text(crate::sql::regclass::quote(&name.name)),
                crate::sql::Type::Unknown,
            );
            return SequenceCall::prepare(&query, local, SearchPath::Public);
        }
        if name.schema.is_some() || !local.has_temp_relation(&name.name) {
            return Ok(None);
        }
        SequenceCall::prepare(select, local, SearchPath::Public)
    }

    pub(super) fn execute_local_sequence(
        &mut self,
        call: &SequenceCall,
        id: u64,
    ) -> Result<Output, SqlError> {
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        let catalog = tx
            .temporary
            .as_deref_mut()
            .ok_or_else(temporary::unsupported)?;
        let value = if call.null {
            Value::Null
        } else {
            match call.operation {
                SequenceOperation::Current | SequenceOperation::Last => {
                    let (name, _, _) = catalog.sequence(id).ok_or_else(temporary::unsupported)?;
                    Value::Integer(*self.sequence_currvals.get(&id).ok_or_else(|| {
                        SqlError::new(
                            "55000",
                            format!(
                                r#"currval of sequence "{name}" is not yet defined in this session"#
                            ),
                        )
                    })?)
                }
                SequenceOperation::Set | SequenceOperation::Next => {
                    let setting = call.value.map(|v| (v, call.called));
                    let n = mutate_sequence(
                        &mut tx.committed,
                        catalog,
                        (&mut self.sequence_currvals, &mut self.sequence_last),
                        &mut [],
                        id,
                        setting,
                        None,
                    )?;
                    // Sequence advances survive rollback, including ROLLBACK TO.
                    // Never propagate private DDL across a transaction boundary.
                    let (_, _, state) = catalog.sequence(id).ok_or_else(temporary::unsupported)?;
                    for base in self
                        .temporary
                        .iter_mut()
                        .chain(tx.points.iter_mut().filter_map(|s| s.temporary.as_mut()))
                    {
                        if base.sequence(id).is_some() {
                            base.set_sequence_state(id, state)?;
                        }
                    }
                    Value::Integer(n)
                }
            }
        };
        tx.executed = true;
        Ok(Output {
            is_query: true,
            relations: Default::default(),
            columns: call.columns(),
            rows: vec![vec![value]],
            tag: "SELECT 1".into(),
        })
    }
}
