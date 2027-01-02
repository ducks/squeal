use super::*;
use crate::sql::parser::TextOrder;

fn position(index: &ordered_index::Definition, term: &Bound) -> Option<(usize, bool)> {
    let Kind::Binary(op, left, right) = &term.kind else {
        return None;
    };
    let Kind::Column(column) = left.kind else {
        return None;
    };
    if !matches!(
        right.kind,
        Kind::Literal(Value::Text(_) | Value::Integer(_))
    ) {
        return None;
    }
    let pattern = match op.as_str() {
        "~<~" | "~>~" | "~<=~" | "~>=~" => true,
        "=" | "<" | ">" | "<=" | ">=" => false,
        _ => return None,
    };
    let order = index.order.as_ref()?;
    let slot = index.columns.iter().enumerate().position(|(i, &key)| {
        key == column
            && !order[i].lower
            && match order[i].class {
                Some(TextOrder::TextPattern | TextOrder::VarcharPattern) => pattern,
                None | Some(TextOrder::Varchar) => !pattern,
                _ => false,
            }
    })?;
    Some((slot, pattern))
}

impl Plan<'_> {
    pub(super) fn mixed_pattern(&mut self) -> bool {
        for idx in &self.table.ordered_indexes {
            if idx.expressions.is_some() || idx.predicate.is_some() || idx.order.is_none() {
                continue;
            }
            let Some(mut terms) = self
                .filters
                .iter()
                .map(|term| position(idx, term).map(|p| (p, *term)))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            if !terms.iter().any(|((_, pattern), _)| *pattern)
                || !terms.iter().any(|((slot, _), _)| *slot == 0)
            {
                continue;
            }
            terms.sort_by_key(|((slot, _), _)| *slot);
            self.conditions = terms.into_iter().map(|(_, term)| term).collect();
            self.filters.clear();
            self.bitmap = true;
            self.disabled = false;
            self.index = Some(Index {
                name: &idx.name,
                column: idx.columns[0],
                access: Access::Pattern(idx),
            });
            return true;
        }
        false
    }
}
