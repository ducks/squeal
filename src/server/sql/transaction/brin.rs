use super::*;
use crate::sql::{Column, Type, Value, regclass};
use parser::{Expr, ExprKind, Item, Select};

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "index maintenance requires a standalone SELECT call with literal arguments",
    )
}

fn block_number(expr: &Expr) -> Result<Option<i64>, SqlError> {
    match &expr.kind {
        ExprKind::Literal(Value::Integer(n), Type::Int4 | Type::Int8) => Ok(Some(*n)),
        ExprKind::Literal(Value::Null, _) => Ok(None),
        ExprKind::UnaryPlus(v) => block_number(v),
        ExprKind::UnaryMinus(v) => block_number(v)?
            .map(|n| {
                n.checked_neg()
                    .ok_or_else(|| SqlError::new("22003", "bigint out of range"))
            })
            .transpose(),
        _ => Err(unsupported()),
    }
}

impl Session {
    pub(super) async fn brin_call(&mut self, select: &Select) -> Result<Option<Output>, SqlError> {
        let [Item::Expr(expr, alias)] = select.items.as_slice() else {
            return Ok(None);
        };
        let function = match &expr.kind {
            ExprKind::Binary(op, left, right)
                if matches!(op.as_str(), ">" | "<" | "=" | ">=" | "<=" | "<>" | "!=")
                    && matches!(right.kind, ExprKind::Literal(Value::Integer(_), _)) =>
            {
                left.as_ref()
            }
            ExprKind::Is(inner, None, _, true) => inner.as_ref(),
            _ => expr,
        };
        let ExprKind::Call(name, args) = &function.kind else {
            return Ok(None);
        };
        let wrapped = !std::ptr::eq(expr, function);
        let gin = name == "gin_clean_pending_list";
        if wrapped && !gin {
            return Ok(None);
        }
        let remove = match name.as_str() {
            "gin_clean_pending_list" | "brin_summarize_range" | "brin_summarize_new_values" => {
                false
            }
            "brin_desummarize_range" => true,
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
            return Err(unsupported());
        }
        let (target, block) = match args.as_slice() {
            [target] if gin || name == "brin_summarize_new_values" => {
                (target, Some(i64::from(u32::MAX)))
            }
            [target, block] if !gin && name != "brin_summarize_new_values" => {
                (target, block_number(block)?)
            }
            _ => return Err(unsupported()),
        };
        let context = self.evaluation_context();
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        let mut relations = tx.working.relation_names();
        if let Some(temp) = &tx.temporary {
            relations.temporary = temp.relation_names().names;
        }
        let arg = match &target.kind {
            ExprKind::Cast(inner, Type::Regclass, ..) => inner.as_ref(),
            _ => target,
        };
        let oid = match &arg.kind {
            ExprKind::Literal(Value::Text(text), Type::Unknown) => Some(
                regclass::input_with_path(text, Some(&relations), context.search_path)
                    .map_err(|e| e.at(arg.position))?,
            ),
            ExprKind::Literal(Value::Relation(id), Type::Regclass) => Some(*id),
            ExprKind::Literal(Value::Null, _) => None,
            _ => return Err(unsupported()),
        };
        let value = if let (Some(oid), Some(block)) = (oid, block) {
            let temporary = relations.temporary.values().any(|id| *id == oid);
            let catalog = if temporary {
                tx.temporary.as_deref_mut().unwrap()
            } else {
                &mut tx.working
            };
            let (table, changed) = if gin {
                catalog.clean_gin(oid, context.role_oid)?
            } else {
                catalog.maintain_brin(oid, block, remove, context.role_oid)?
            };
            tx.lock_relations([table, oid], "ShareUpdateExclusiveLock");
            tx.dirty |= !temporary && changed != 0;
            if remove {
                Value::Text(String::new())
            } else {
                Value::Integer(changed)
            }
        } else {
            Value::Null
        };
        let (value, ty, label) = if wrapped {
            let mut projection = expr.clone();
            let (ExprKind::Binary(_, inner, _) | ExprKind::Is(inner, ..)) = &mut projection.kind
            else {
                unreachable!()
            };
            inner.kind = ExprKind::Literal(value, Type::Int8);
            let bound = crate::sql::bind::bind(&projection, &[])?;
            (
                crate::sql::bind::evaluate(&bound, &[], &[], context)?,
                bound.ty,
                bound.label,
            )
        } else {
            (
                value,
                if gin {
                    Type::Int8
                } else if remove {
                    Type::Void
                } else {
                    Type::Int4
                },
                name.clone(),
            )
        };
        tx.executed = true;
        if idle {
            self.sync().await?;
        }
        Ok(Some(Output {
            is_query: true,
            relations: Default::default(),
            columns: vec![Column {
                qualifier: None,
                name: alias.clone().unwrap_or(label),
                ty,
            }],
            rows: vec![vec![value]],
            tag: "SELECT 1".into(),
        }))
    }
}
