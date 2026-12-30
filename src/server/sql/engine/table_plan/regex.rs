use super::*;

// Default ascending name and text keys use byte order with NULLs last.
// Keep the original regex in Plan.filters for every selected tuple.
pub(super) struct Probe<'a> {
    index: &'a ordered_index::Definition,
    lower: String,
    upper: Option<String>,
}

fn successor(prefix: &str) -> Option<String> {
    for (i, c) in prefix.char_indices().rev() {
        let next = match c {
            char::MAX => continue,
            '\u{d7ff}' => '\u{e000}',
            c => char::from_u32(c as u32 + 1)?,
        };
        let mut s = prefix[..i].to_owned();
        s.push(next);
        return Some(s);
    }
    None
}

impl<'a> Probe<'a> {
    pub(super) fn build(table: &'a Table, filter: &Bound) -> Option<Self> {
        let Kind::Binary(op, left, right) = &filter.kind else {
            return None;
        };
        if op != "~" || right.ty != Type::Text || !matches!(left.ty, Type::Name | Type::Text) {
            return None;
        }
        let (Kind::Column(column), Kind::Literal(Value::Text(pattern))) = (&left.kind, &right.kind)
        else {
            return None;
        };
        let index = table.ordered_indexes.iter().find(|idx| {
            idx.columns.first() == Some(column)
                && idx.order.is_none()
                && idx.expressions.is_none()
                && idx.predicate.is_none()
        })?;
        let (lower, exact) = crate::sql::text_search_fields::prefix(pattern)?;
        let upper = if exact {
            None
        } else {
            Some(successor(&lower)?)
        };
        Some(Self {
            index,
            lower,
            upper,
        })
    }

    pub(super) fn name(&self) -> &str {
        &self.index.name
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let positions = &self.index.positions;
        let column = self.index.columns[0];
        let start = positions
            .partition_point(|&i| matches!(&table.rows[i][column],Value::Text(s) if s<&self.lower));
        for &i in &positions[start..] {
            let row = &table.rows[i];
            let Value::Text(value) = &row[column] else {
                break;
            };
            let past_end = match &self.upper {
                Some(upper) => value >= upper,
                None => value != &self.lower,
            };
            if past_end || !emit(row)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn condition(&self, table: &Table) -> String {
        let key = quote(&table.columns[self.index.columns[0]].name);
        let literal = |s: &str| format!("'{}'::text", s.replace('\'', "''"));
        let low = literal(&self.lower);
        match &self.upper {
            Some(upper) => format!("(({key} >= {low}) AND ({key} < {}))", literal(upper)),
            None => format!("({key} = {low})"),
        }
    }
}
