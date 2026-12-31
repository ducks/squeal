use super::*;
use crate::sql::{order, parser::WindowOrder};

// Keep window operands local to SELECT targets. Binding them with ordinary
// scalar calls would also allow them in WHERE, defaults or aggregate inputs.
pub(super) fn arithmetic(
    expr: &Expr,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
    depth: usize,
) -> Result<Option<Bound>> {
    use crate::sql::parser::ExprKind;
    if depth > 64 {
        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
    }
    let nested = |e| arithmetic(e, columns, aliases, context, depth + 1);
    match &expr.kind {
        ExprKind::Call(name, _) if name == "\0row_number" => Ok(Some(Bound {
            ty: Type::Int8,
            kind: Kind::RowNumber,
            label: "row_number".into(),
        })),
        ExprKind::Cast(inner, ty, ..) => nested(inner)?
            .map(|value| bind::coerce_mode_with_context(value, *ty, true, context))
            .transpose(),
        ExprKind::Binary(op, a, b) if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%" | "^") => {
            let (left, right) = (nested(a)?, nested(b)?);
            if left.is_none() && right.is_none() {
                return Ok(None);
            }
            let operand = |bound: Option<Bound>, source| match bound {
                Some(value) => Ok(value),
                None => bind::bind_with_aliases(source, columns, aliases, context),
            };
            bind::arithmetic(
                op,
                operand(left, a)?,
                operand(right, b)?,
                expr.position,
                context,
            )
            .map(Some)
        }
        _ => Ok(None),
    }
}

pub(super) struct Plan {
    key: Key,
    lag: bool,
    pub(super) rank: bool,
    destination: usize,
    descending: bool,
    nulls_first: bool,
}

enum Key {
    Output(usize),
    Source(usize),
}

impl Plan {
    pub(super) fn bind(
        window: WindowOrder,
        projections: &[Bound],
        columns: &[Column],
        aliases: &BTreeMap<String, String>,
        binding: BindingContext,
    ) -> Result<Self> {
        let key = bind::bind_with_aliases(&window.key, columns, aliases, binding)?;
        order::require_ordering(key.ty, window.key.position)?;
        let mut destinations = projections
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p.kind, Kind::RowNumber | Kind::Lag(_)));
        let destination = destinations.next().expect("ordered window projection").0;
        if destinations.next().is_some() {
            return Err(SqlError::new(
                "0A000",
                "multiple ordered windows are unsupported",
            ));
        }
        let lag = matches!(projections[destination].kind, Kind::Lag(_));
        let key = if let Some(i) = projections.iter().position(|v| v == &key) {
            Key::Output(i)
        } else if let (true, Kind::Column(slot)) = (lag || window.rank, key.kind) {
            Key::Source(slot)
        } else {
            return Err(SqlError::new(
                "0A000",
                "window ordering requires a projected column",
            ));
        };
        Ok(Self {
            lag,
            rank: window.rank,
            key,
            destination,
            descending: window.descending,
            nulls_first: window.nulls_first,
        })
    }

    pub(super) fn spatial_key<'a>(&self, projections: &'a [Bound]) -> Option<&'a Bound> {
        if !self.rank || self.descending || self.nulls_first {
            return None;
        }
        if let Key::Output(i) = self.key {
            let key = &projections[i];
            if matches!(&key.kind,Kind::Binary(op,l,_) if op=="<->"&&crate::sql::geometry::polygon::region(l.ty))
            {
                return Some(key);
            }
        }
        None
    }

    pub(super) fn hidden_key(&self) -> Option<usize> {
        match self.key {
            Key::Source(i) => Some(i),
            Key::Output(_) => None,
        }
    }

    fn value<'a>(&self, row: &'a materialized_select::Row) -> &'a Value {
        match self.key {
            Key::Output(i) => &row.0[i],
            Key::Source(_) => row.1.last().expect("retained window key"),
        }
    }

    // Window operations follow grouping and HAVING, before the final ORDER BY.
    pub(super) fn apply(
        &self,
        rows: &mut [materialized_select::Row],
        order: &[(order::Key, bool)],
    ) {
        rows.sort_by(|a, b| {
            let (a, b) = (self.value(a), self.value(b));
            let cmp = order::compare(a, b);
            let reverse = if matches!(a, Value::Null) || matches!(b, Value::Null) {
                self.nulls_first
            } else {
                self.descending
            };
            if reverse { cmp.reverse() } else { cmp }
        });
        let mut previous = Value::Null;
        let mut rank = 1;
        for (index, entry) in rows.iter_mut().enumerate() {
            if self.rank {
                let key = self.value(entry);
                if !order::compare(&previous, key).is_eq() {
                    rank = index as i64 + 1;
                    previous = key.clone();
                }
            }
            let (row, keys, _) = entry;
            if self.lag {
                // Shift the already materialized argument, preserving NULLs
                // and never re-evaluating a volatile source expression.
                std::mem::swap(&mut previous, &mut row[self.destination]);
            } else {
                row[self.destination] =
                    Value::Integer(if self.rank { rank } else { index as i64 + 1 });
            }
            for ((key, _), value) in order.iter().zip(keys) {
                if matches!(key, order::Key::Output(i) if *i == self.destination) {
                    *value = row[self.destination].clone();
                }
            }
        }
    }
}
