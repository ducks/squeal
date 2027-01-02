use super::*;

// Default ascending name and text keys use byte order with NULLs last.
// Keep the original regex in Plan.filters for every selected tuple.
pub(super) struct Probe<'a> {
    index: &'a ordered_index::Definition,
    lower: String,
    upper: Option<String>,
    bpchar: bool,
    unbounded: bool,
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
            bpchar: false,
            unbounded: false,
        })
    }

    pub(super) fn like(table: &'a Table, filter: &Bound, bitmap: bool) -> Option<Self> {
        let Kind::Binary(op, left, right) = &filter.kind else {
            return None;
        };
        let Kind::Literal(Value::Text(pattern)) = &right.kind else {
            return None;
        };
        if !matches!(op.as_str(), "~~" | "~~*") {
            return None;
        }
        let (column, bpchar) = match &left.kind {
            Kind::Column(i) if left.ty == Type::Name => (*i, false),
            Kind::Cast(arg, _)
                if left.ty == Type::Scalar(crate::sql::discovery::Kind::Bpchar)
                    && matches!(arg.ty, Type::Collated(crate::sql::collation::Locale::C)) =>
            {
                let Kind::Column(i) = arg.kind else {
                    return None;
                };
                (i, true)
            }
            _ => return None,
        };
        if bpchar && !bitmap {
            return None;
        }
        let index = table.ordered_indexes.iter().find(|idx| {
            idx.columns.first() == Some(&column)
                && idx.expressions.is_none()
                && idx.predicate.is_none()
                && if bpchar {
                    idx.order.as_ref().is_some_and(|keys| {
                        let first = &keys[0];
                        !first.lower
                            && !first.descending
                            && !first.nulls_first
                            && first.class == Some(crate::sql::parser::TextOrder::Bpchar)
                    })
                } else {
                    idx.order.is_none()
                }
        })?;
        let mut chars = pattern.chars();
        let mut lower = String::new();
        let mut exact = true;
        while let Some(c) = chars.next() {
            if matches!(c, '%' | '_') {
                exact = false;
                break;
            }
            let c = if c == '\\' { chars.next()? } else { c };
            if op == "~~*" && (!c.is_ascii() || c.is_ascii_alphabetic()) {
                exact = false;
                break;
            }
            lower.push(c);
        }
        if bpchar && lower.ends_with(' ') {
            return None;
        }
        let unbounded = lower.is_empty() && !exact;
        if bitmap && unbounded {
            return None;
        }
        let upper = if exact || unbounded {
            None
        } else {
            Some(successor(&lower)?)
        };
        Some(Self {
            index,
            lower,
            upper,
            bpchar,
            unbounded,
        })
    }

    pub(super) fn column(&self) -> usize {
        self.index.columns[0]
    }

    pub(super) fn bounded(&self) -> bool {
        !self.unbounded
    }

    pub(super) fn name(&self) -> &str {
        &self.index.name
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        bitmap: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let positions = &self.index.positions;
        let column = self.index.columns[0];
        let value = |i: usize| match &table.rows[i][column] {
            Value::Text(s) if self.bpchar => Some(s.trim_end_matches(' ')),
            Value::Text(s) => Some(s.as_str()),
            _ => None,
        };
        let start =
            positions.partition_point(|&i| value(i).is_some_and(|s| s < self.lower.as_str()));
        let candidates = positions[start..].iter().copied().take_while(|&i| {
            value(i).is_some_and(|s| {
                self.unbounded
                    || match &self.upper {
                        Some(upper) => s < upper.as_str(),
                        None => s == self.lower,
                    }
            })
        });
        if bitmap {
            let mut hits = vec![false; table.rows.len()];
            for i in candidates {
                hits[i] = true
            }
            for (row, hit) in table.rows.iter().zip(hits) {
                if hit && !emit(row)? {
                    break;
                }
            }
        } else {
            for i in candidates {
                if !emit(&table.rows[i])? {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn condition(&self, table: &Table) -> String {
        let key = quote(&table.columns[self.index.columns[0]].name);
        let (key, ty) = if self.bpchar {
            (format!("({key})::bpchar"), "bpchar")
        } else {
            (key, "text")
        };
        let literal = |s: &str| format!("'{}'::{ty}", s.replace('\'', "''"));
        let low = literal(&self.lower);
        match &self.upper {
            Some(upper) => format!("(({key} >= {low}) AND ({key} < {}))", literal(upper)),
            None => format!("({key} = {low})"),
        }
    }
}
