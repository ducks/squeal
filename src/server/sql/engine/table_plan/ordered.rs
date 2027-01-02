use super::*;

fn comparison(key: &ordered_index::Definition, term: &Bound) -> bool {
    match &term.kind {
        Kind::Binary(op, a, b) => {
            matches!(op.as_str(), "<" | "<=" | "=" | ">=" | ">")
                && matches!(a.kind,Kind::Column(i) if key.columns.contains(&i))
                && (matches!(b.kind, Kind::Literal(_))
                    || matches!(&b.kind, Kind::Cast(arg,_) if b.ty==Type::Oid && matches!(arg.kind,Kind::Literal(Value::Integer(_)))))
        }
        Kind::RowCompare(op, pairs) => {
            matches!(op.as_str(), "<" | "<=" | ">=" | ">")
                && !pairs.is_empty()
                && pairs.iter().all(|p| comparison(key, p))
        }
        _ => false,
    }
}
impl Plan<'_> {
    // A predicate on a suffix does not break the ordering of the full
    // index. Walk the stored positions and recheck each key comparison.
    pub(super) fn use_ordered_key(&mut self, query: &PreparedSelect<'_>) -> bool {
        if query.order.len() < 2
            || self.filters.is_empty()
            || self.count_rows
            || self.window
            || query.distinct
        {
            return false;
        }
        let backward = query.order[0].1;
        let Some(index) = self.table.ordered_indexes.iter().find(|idx| {
            idx.predicate.is_none()
                && idx.order.is_none()
                && idx.expressions.is_none()
                && query.order.len() <= idx.columns.len()
                && query
                    .order
                    .iter()
                    .zip(&idx.columns)
                    .all(|((key, desc), col)| {
                        let expr = match key {
                            Key::Expression(expr) => expr,
                            Key::Output(slot) => &query.projections[*slot],
                        };
                        *desc == backward && matches!(expr.kind,Kind::Column(c) if c==*col)
                    })
                && query
                    .projections
                    .iter()
                    .all(|expr| matches!(expr.kind,Kind::Column(i) if idx.columns.contains(&i)))
                && self.filters.iter().all(|p| comparison(idx, p))
        }) else {
            return false;
        };
        self.index = Some(Index {
            name: &index.name,
            column: index.columns[0],
            access: Access::Ordinary(index),
        });
        self.direction = Some(backward);
        self.covering = true;
        self.disabled = false;
        self.ordered_key = Some(index);
        self.conditions = std::mem::take(&mut self.filters);
        true
    }
}
