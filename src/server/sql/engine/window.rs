use super::*;
use crate::sql::{order, parser::WindowOrder};

pub(super) struct Plan {
    key: usize,
    destination: usize,
    descending: bool,
    nulls_first: bool,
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
        let key = projections
            .iter()
            .position(|v| v == &key)
            .ok_or_else(|| SqlError::new("0A000", "window ordering requires a projected column"))?;
        order::require_ordering(projections[key].ty, window.key.position)?;
        let mut destinations = projections
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p.kind, Kind::RowNumber));
        let destination = destinations
            .next()
            .expect("ordered row_number projection")
            .0;
        if destinations.next().is_some() {
            return Err(SqlError::new(
                "0A000",
                "multiple ordered windows are unsupported",
            ));
        }
        Ok(Self {
            key,
            destination,
            descending: window.descending,
            nulls_first: window.nulls_first,
        })
    }

    // Window numbering follows grouping and HAVING, before the final ORDER BY.
    pub(super) fn number(
        &self,
        rows: &mut [materialized_select::Row],
        order: &[(order::Key, bool)],
    ) {
        rows.sort_by(|(a, _, _), (b, _, _)| {
            let (a, b) = (&a[self.key], &b[self.key]);
            let cmp = order::compare(a, b);
            let reverse = if matches!(a, Value::Null) || matches!(b, Value::Null) {
                self.nulls_first
            } else {
                self.descending
            };
            if reverse { cmp.reverse() } else { cmp }
        });
        for (index, (row, keys, _)) in rows.iter_mut().enumerate() {
            let number = Value::Integer(index as i64 + 1);
            row[self.destination] = number.clone();
            for ((key, _), value) in order.iter().zip(keys) {
                if matches!(key, order::Key::Output(i) if *i == self.destination) {
                    *value = number.clone();
                }
            }
        }
    }
}
