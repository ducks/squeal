use super::*;
use crate::sql::attribute_args;
use crate::sql::{Column, Type, Value, bind, restore_args};
use parser::{Expr, ExprKind, Item, Select};

fn literal(arg: &Expr) -> bool {
    match &arg.kind {
        ExprKind::Cast(inner, ..) | ExprKind::UnaryPlus(inner) | ExprKind::UnaryMinus(inner) => {
            literal(inner)
        }
        ExprKind::Array(items, _) => items.iter().all(literal),
        ExprKind::Literal(..) => true,
        _ => false,
    }
}

enum Import {
    Relation(restore_args::Stats),
    Attribute(attribute_args::Stats),
}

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
        let (attribute, clear) = match name.as_str() {
            "pg_restore_relation_stats" => (false, false),
            "pg_clear_relation_stats" => (false, true),
            "pg_restore_attribute_stats" => (true, false),
            "pg_clear_attribute_stats" => (true, true),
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
            if !literal(arg) {
                return Err(SqlError::new(
                    "0A000",
                    "statistics updates require literal arguments",
                ));
            }
            let expr = bind::bind_with_context(arg, &[], context.into())?;
            values.push((expr.ty, bind::evaluate(&expr, &[], &[], context)?));
        }
        let mut warnings = Vec::new();
        let stats = if attribute {
            attribute_args::parse(clear, &values, &mut warnings).map(Import::Attribute)
        } else {
            restore_args::parse(clear, &values, &mut warnings).map(Import::Relation)
        };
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
        let (schema, relation) = match &stats {
            Import::Relation(args) => (&args.schema, &args.name),
            Import::Attribute(args) => (&args.schema, &args.name),
        };
        let temporary = schema == "pg_temp";
        let catalog = if temporary {
            tx.temporary
                .as_deref_mut()
                .ok_or_else(|| SqlError::new("3F000", "schema \"pg_temp\" does not exist"))?
        } else {
            &mut tx.working
        };
        let (table, index) = catalog.stats_target(schema, relation, context.role_oid)?;
        self.notices.extend(
            warnings
                .into_iter()
                .filter(|w| w.code == "22023")
                .filter_map(|w| self.settings.warning(w)),
        );

        let oid = index.unwrap_or(table);
        let success = match stats {
            Import::Relation(args) => {
                catalog.set_relation_stats(
                    oid,
                    args.pages,
                    args.tuples,
                    args.visible,
                    args.frozen,
                )?;
                args.success
            }
            Import::Attribute(args) => {
                let mut diagnostics = Vec::new();
                let updated =
                    catalog.update_attribute_stats(oid, args, clear, &mut diagnostics, context);
                self.notices
                    .extend(diagnostics.into_iter().filter_map(|mut warning| {
                        warning.warning = true;
                        self.settings.warning(warning)
                    }));
                updated?
            }
        };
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
            (Type::Bool, Value::Bool(success))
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
