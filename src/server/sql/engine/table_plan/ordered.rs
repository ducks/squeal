use super::*;

pub(in crate::sql::engine) fn integer_array(plan: &crate::sql::scalar_array::Plan) -> bool {
    use crate::sql::array::Element;
    !plan.all
        && matches!(plan.left.kind, Kind::Column(_))
        && matches!(plan.left.ty, Type::Int2 | Type::Int4 | Type::Int8)
        && matches!(
            plan.array.ty,
            Type::Array(Element::Int2 | Element::Int4 | Element::Int8)
        )
        && (matches!(plan.array.kind, Kind::Literal(_))
            || matches!(&plan.array.kind,Kind::Cast(arg,_) if matches!(arg.kind,Kind::Literal(_))))
        && matches!(&plan.comparison.kind,Kind::Binary(op,_,_) if op=="=")
}

pub(super) fn membership(list: &crate::sql::in_list::Plan) -> bool {
    let [group] = list.groups.as_slice() else {
        return false;
    };
    fn constant(v: &Bound) -> bool {
        match &v.kind {
            Kind::Literal(Value::Integer(_) | Value::Scalar(_, _)) => true,
            Kind::Cast(inner, _) => matches!(inner.kind, Kind::Literal(Value::Integer(_))),
            _ => false,
        }
    }
    !list.negate
        && matches!(list.left.kind, Kind::Column(_))
        && list.left.ty == group.left_type
        && matches!(
            list.left.ty,
            Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Oid
                | Type::Scalar(crate::sql::discovery::Kind::OidVector)
        )
        && group.values.len() >= 2
        && group.values.iter().all(constant)
}
pub(super) fn ordered_distinct(query: &PreparedSelect<'_>) -> bool {
    let [projection] = query.projections.as_slice() else {
        return false;
    };
    let Some(Kind::In(list)) = query.filter.as_ref().map(|f| &f.kind) else {
        return false;
    };
    query.distinct && query.distinct_on.is_none() && membership(list) && projection == &list.left
}

// When the first key has an integer IN list, coalesce duplicate targets
// before searching. Each matching range is disjoint in index order.
pub(super) fn ranges<'a>(
    table: &Table,
    key: &'a ordered_index::Definition,
    conditions: &[&Bound],
) -> Vec<&'a [usize]> {
    let column = key.columns[0];
    let entries = key.positions.as_slice();
    let Some(mut targets) = conditions.iter().find_map(|term| {
        let Kind::In(list) = &term.kind else {
            return None;
        };
        if !matches!(list.left.kind,Kind::Column(i) if i==column) {
            return None;
        }
        list.groups[0]
            .values
            .iter()
            .map(|v| match v.kind {
                Kind::Literal(Value::Integer(n)) => Some(n),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
    }) else {
        return vec![entries];
    };
    targets.sort_unstable();
    targets.dedup();
    targets
        .into_iter()
        .map(|n| {
            let lo = entries
                .partition_point(|&i| matches!(table.rows[i][column],Value::Integer(x) if x<n));
            let hi = entries
                .partition_point(|&i| matches!(table.rows[i][column],Value::Integer(x) if x<=n));
            &entries[lo..hi]
        })
        .collect()
}

fn priority(idx: &ordered_index::Definition, term: &Bound) -> (usize, bool) {
    let left = match &term.kind {
        Kind::Binary(_, a, _) => a,
        Kind::In(list) => &list.left,
        Kind::ScalarArray(plan) => &plan.left,
        Kind::Is(arg, None, _) => arg,
        Kind::RowCompare(_, pairs) => return (priority(idx, &pairs[0]).0, false),
        _ => unreachable!(),
    };
    let Kind::Column(col) = left.kind else {
        unreachable!()
    };
    // Ordinary clauses keep restriction order. Equivalence-derived
    // equalities are appended after restrictions on the same key.
    let equality = matches!(&term.kind,Kind::Binary(op,_,_) if op=="=");
    (
        idx.columns.iter().position(|&c| c == col).unwrap(),
        equality,
    )
}

fn comparison(key: &ordered_index::Definition, term: &Bound) -> bool {
    match &term.kind {
        Kind::ScalarArray(plan) => {
            integer_array(plan)
                && matches!(plan.left.kind,Kind::Column(i) if key.columns.contains(&i))
        }
        Kind::Is(arg, None, _) => matches!(arg.kind,Kind::Column(i) if key.columns.contains(&i)),
        Kind::In(list) => {
            membership(list) && matches!(list.left.kind,Kind::Column(i) if key.columns.contains(&i))
        }
        Kind::Binary(op, a, b) => {
            matches!(op.as_str(), "<" | "<=" | "=" | ">=" | ">")
                && matches!(a.kind,Kind::Column(i) if key.columns.contains(&i))
                && (matches!(b.kind, Kind::Literal(_))
                    || matches!(&b.kind, Kind::Cast(arg,_) if matches!(b.ty,Type::Oid|Type::Int2|Type::Int4|Type::Int8) && matches!(arg.kind,Kind::Literal(Value::Integer(_)))))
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
        let repeated_nulls = self.filters.len() > 1
            && self
                .filters
                .iter()
                .all(|f| matches!(f.kind, Kind::Is(_, None, _)));
        let ranges=self.filters.len()>1 && self.filters.iter().any(|f| matches!(&f.kind,Kind::Binary(op,left,_) if matches!(op.as_str(),"<"|"<="|">"|">=")&&matches!(left.ty,Type::Int2|Type::Int4|Type::Int8)));
        let row_compare =
            matches!(self.filters.as_slice(),[term] if matches!(term.kind, Kind::RowCompare(_, _)));
        let covers = |idx: &ordered_index::Definition| {
            query
                .projections
                .iter()
                .all(|expr| matches!(expr.kind,Kind::Column(i) if idx.columns.contains(&i)))
        };
        if (query.order.len() < 2
            && !ranges
            && !row_compare
            && !repeated_nulls
            && !self
                .filters
                .iter()
                .any(|f| matches!(f.kind, Kind::In(_) | Kind::ScalarArray(_))))
            || self.filters.is_empty()
            || self.count_rows
            || self.window
            || (query.distinct && !self.ordered_unique)
        {
            return false;
        }
        let backward = query.order.first().is_some_and(|entry| entry.1);
        let Some(index) = self.table.ordered_indexes.iter().find(|idx| {
            idx.predicate.is_none()
                && (!self.ordered_unique
                    || matches!(query.projections[0].kind,Kind::Column(i) if i==idx.columns[0]))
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
                && (row_compare || covers(idx))
                && self.filters.iter().all(|p| comparison(idx, p))
        }) else {
            return false;
        };
        self.index = Some(Index {
            name: &index.name,
            column: index.columns[0],
            access: Access::Ordinary(index),
        });
        let descriptor = self.index.as_ref().expect("chosen index");
        for term in &self.filters {
            if let Some((lower, upper)) = range(term, descriptor) {
                self.bounds.0 = self.bounds.0.max(lower);
                self.bounds.1 = self.bounds.1.min(upper);
            }
        }
        self.direction = Some(backward);
        self.covering = covers(index);
        self.disabled = false;
        self.ordered_key = Some(index);
        self.conditions = std::mem::take(&mut self.filters);
        self.conditions.sort_by_key(|term| priority(index, term));
        true
    }
}
