//! Evaluate a bounded nextval target only for rows demanded after ordering.
use super::*;
use crate::sql::{
    Type, Value,
    parser::{ExprKind, Item, Select, Source},
};

pub(super) struct Projection {
    slot: usize,
    input: Select,
    target: Select,
}

impl Projection {
    pub(super) fn bind(select: &Select) -> Option<Self> {
        if select.distinct
            || select.with_ties
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || select.having.is_some()
            || !select.group_by.is_empty()
            || select.offset.is_some()
            || select.limit.is_none()
            || select.filter.is_some()
            || !matches!(select.sources.as_slice(), [Source::Table(..)])
        {
            return None;
        }
        let [(key, _)] = select.order.as_slice() else {
            return None;
        };
        let ExprKind::Column(_, sort) = &key.kind else {
            return None;
        };
        let mut next = None;
        for (i, item) in select.items.iter().enumerate() {
            let Item::Expr(expr, alias) = item else {
                return None;
            };
            match &expr.kind {
                ExprKind::Column(..) => {}
                ExprKind::Call(name, _)
                    if name == "nextval"
                        && next.is_none()
                        && alias.as_deref().unwrap_or(name) != sort =>
                {
                    next = Some(i)
                }
                _ => return None,
            }
        }
        let slot = next?;
        let mut target = select.clone();
        target.items = vec![select.items[slot].clone()];
        target.sources.clear();
        target.order.clear();
        target.limit = None;
        let mut input = select.clone();
        let Item::Expr(expr, label) = &mut input.items[slot] else {
            unreachable!()
        };
        // Keep the declared output type and ordinal while the ordinary
        // SELECT planner binds, sorts and limits the input columns.
        expr.kind = ExprKind::Literal(Value::Null, Type::Int8);
        label.get_or_insert_with(|| "nextval".into());
        Some(Self {
            slot,
            input,
            target,
        })
    }
}

impl Session {
    pub(super) async fn project_sequence(
        &mut self,
        projection: Projection,
        explain: bool,
        failure: &mut Option<SqlError>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let call = if let Some(local) = self.local_sequence_call(&projection.target)? {
            local
        } else {
            let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &self.ownership else {
                unreachable!()
            };
            SequenceCall::prepare(
                &projection.target,
                &tx.working,
                self.evaluation_context().search_path,
            )?
            .ok_or_else(|| SqlError::new("XX000", "unresolved nextval projection"))?
        };
        if explain {
            let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &self.ownership else {
                unreachable!()
            };
            let id = call
                .identity
                .ok_or_else(|| SqlError::new("0A000", "unsupported null sequence plan"))?;
            let (name, _, _) = tx
                .temporary
                .as_deref()
                .and_then(|c| c.sequence(id))
                .or_else(|| tx.working.sequence(id))
                .ok_or_else(|| SqlError::new("42P01", "missing sequence"))?;
            let output = tx.working.explain_nextval(
                projection.input,
                projection.slot,
                name,
                self.evaluation_context(),
            )?;
            if idle {
                self.sync().await?;
            }
            return Ok((output, None));
        }
        let (mut output, notice) = self
            .execute_command(Statement::Select(projection.input), failure)
            .await?;
        for i in 0..output.rows.len() {
            self.check_statement_timeout()?;
            match self.execute_sequence_call(&call) {
                Ok(mut result) => output.rows[i][projection.slot] = result.rows[0].remove(0),
                Err(error) => {
                    output.rows.truncate(i);
                    output.tag.clear();
                    *failure = Some(error);
                    return Ok((output, notice));
                }
            }
        }
        if idle && failure.is_none() {
            self.sync().await?;
        }
        Ok((output, notice))
    }
}
