use super::*;
use crate::sql::{Column, Type, Value, attribute_args};
use parser::{Expr, ExprKind, Item, JoinType, Select, Source, TableFunction};

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "lateral statistics updates require a single input and projected result",
    )
}

// Limit the projection to row expressions. Aggregates and set-returning
// functions change the number of times a volatile function would be called.
fn scalar(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Column(..) | ExprKind::Literal(..) => true,
        ExprKind::Cast(a, ..) | ExprKind::UnaryMinus(a) | ExprKind::UnaryPlus(a) => scalar(a),
        ExprKind::Binary(_, a, b) => scalar(a) && scalar(b),
        _ => false,
    }
}
impl Session {
    pub(super) async fn lateral_stats(
        &mut self,
        select: &Select,
        failure: &mut Option<SqlError>,
    ) -> Result<Option<Output>, SqlError> {
        let [Source::Join(left, right, _, JoinType::Cross)] = select.sources.as_slice() else {
            return Ok(None);
        };
        let Source::TableFunction(TableFunction::RestoreAttributeStats, args, alias, labels) =
            right.as_ref()
        else {
            return Ok(None);
        };
        if labels.len() > 1
            || !matches!(left.as_ref(), Source::Table(..))
            || select.distinct
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || select.having.is_some()
            || !select.group_by.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
            || !args.iter().all(scalar)
            || args.is_empty()
        {
            return Err(unsupported());
        }
        let Some((Item::Star(Some(label)), projection)) = select.items.split_last() else {
            return Err(unsupported());
        };
        if alias != label
            || !projection
                .iter()
                .all(|i| matches!(i,Item::Expr(e,_) if scalar(e)))
        {
            return Err(unsupported());
        }

        // Materialize the qualifying input and all arguments before updating
        // the catalog. A scan of pg_stats must not see its own new entries.
        let mut input = select.clone();
        input.sources = vec![*left.clone()];
        input.items.pop();
        input
            .items
            .extend(args.iter().cloned().map(|e| Item::Expr(e, None)));
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let context = self.evaluation_context();
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        let plan = engine::prepare_select_with_parameters_with_context(
            input,
            &tx.working,
            &[],
            context.into(),
        )?;
        if let Some(locks) = tx.reads.as_mut() {
            plan.record_reads(&tx.working, context.scans, locks)?;
        }
        let mut output = plan.execute_with_context(&[], context)?;
        let columns = output.columns.split_off(projection.len());
        if columns.len() != args.len() {
            return Err(unsupported());
        }
        let mut staged = tx.working.clone();
        let mut locked = std::collections::BTreeSet::new();
        output.columns.push(Column {
            name: labels.first().unwrap_or(alias).clone(),
            qualifier: Some(alias.clone()),
            ty: Type::Bool,
        });
        for (n, row) in output.rows.iter_mut().enumerate() {
            let result = (|| -> Result<bool, SqlError> {
                context.check_timeout()?;
                let pairs = columns
                    .iter()
                    .zip(row.drain(projection.len()..))
                    .map(|(c, v)| (c.ty, v))
                    .collect::<Vec<_>>();
                let mut notices = Vec::new();
                let args = attribute_args::parse(false, &pairs, &mut notices);
                self.notices
                    .extend(notices.drain(..).filter_map(|n| self.settings.warning(n)));
                let args = args?;
                if args.schema == "pg_temp" {
                    return Err(unsupported());
                }
                let (table, index) =
                    staged.stats_target(&args.schema, &args.name, context.role_oid)?;
                locked.insert(table);
                locked.extend(index);
                let success = staged.update_attribute_stats(
                    index.unwrap_or(table),
                    args,
                    false,
                    &mut notices,
                    context,
                );
                self.notices.extend(
                    notices
                        .into_iter()
                        .filter_map(|n| self.settings.stats_diagnostic(n)),
                );
                success
            })();
            match result {
                Ok(success) => row.push(Value::Bool(success)),
                Err(error) => {
                    // Earlier rows may already be observable on the wire. No
                    // changes from this statement reach the transaction.
                    output
                        .rows
                        .truncate(if select.order.is_empty() { n } else { 0 });
                    *failure = Some(error);
                    return Ok(Some(output));
                }
            }
        }
        if !locked.is_empty() {
            tx.lock_relations(locked, "ShareUpdateExclusiveLock");
            tx.working = staged;
            tx.dirty = true;
        }
        tx.executed = true;
        if idle {
            self.sync().await?;
        }
        Ok(Some(output))
    }
}
