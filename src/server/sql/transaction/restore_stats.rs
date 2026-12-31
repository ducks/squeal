use super::*;
use crate::sql::{Column, Type, Value, bind, restore_args};
use parser::{Expr, ExprKind, Item, Select};

impl Session {
    pub(super) async fn restore_stats(
        &mut self,
        select: &Select,
    ) -> Result<Option<Output>, SqlError> {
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
        let clear = match name.as_str() {
            "pg_restore_relation_stats" => false,
            "pg_clear_relation_stats" => true,
            _ => return Ok(None),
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
            return Err(SqlError::new(
                "0A000",
                "statistics updates require a standalone SELECT call",
            ));
        }
        let context = self.evaluation_context();
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let mut inner = arg;
            while let ExprKind::Cast(e, ..) | ExprKind::UnaryPlus(e) | ExprKind::UnaryMinus(e) =
                &inner.kind
            {
                inner = e;
            }
            if !matches!(inner.kind, ExprKind::Literal(..)) {
                return Err(SqlError::new(
                    "0A000",
                    "statistics updates require literal arguments",
                ));
            }
            let expr = bind::bind_with_context(arg, &[], context.into())?;
            values.push((expr.ty, bind::evaluate(&expr, &[], &[], context)?));
        }
        let mut warnings = Vec::new();
        let stats = restore_args::parse(clear, &values, &mut warnings);
        // Pair validation precedes relation lookup. Bounds are checked only once
        // the target and permissions have been resolved.
        self.notices.extend(
            warnings
                .iter()
                .filter(|w| w.code != "22023")
                .filter_map(|w| self.settings.warning(w.clone())),
        );
        let stats = stats?;
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        let temporary = stats.schema == "pg_temp";
        let catalog = if temporary {
            tx.temporary
                .as_deref_mut()
                .ok_or_else(|| SqlError::new("3F000", "schema \"pg_temp\" does not exist"))?
        } else {
            &mut tx.working
        };
        let (table, index) = catalog.stats_target(&stats.schema, &stats.name, context.role_oid)?;
        self.notices.extend(
            warnings
                .into_iter()
                .filter(|w| w.code == "22023")
                .filter_map(|w| self.settings.warning(w)),
        );

        catalog.set_relation_stats(
            index.unwrap_or(table),
            stats.pages,
            stats.tuples,
            stats.visible,
            stats.frozen,
        )?;
        tx.executed = true;
        tx.lock_relations(
            std::iter::once(table).chain(index),
            "ShareUpdateExclusiveLock",
        );
        tx.dirty |= !temporary;
        if idle {
            self.sync().await?;
        }
        let (ty, value) = if clear {
            (Type::Void, Value::Text(String::new()))
        } else {
            (Type::Bool, Value::Bool(stats.success))
        };
        Ok(Some(Output {
            is_query: true,
            relations: Default::default(),
            columns: vec![Column {
                qualifier: None,
                name: alias.as_ref().unwrap_or(name).clone(),
                ty,
            }],
            rows: vec![vec![value]],
            tag: "SELECT 1".into(),
        }))
    }
}
