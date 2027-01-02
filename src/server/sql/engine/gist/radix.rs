// Store the leaves in byte order. A prefix then occupies one contiguous
// range, with child boundaries located by the next differing byte.
use super::*;

impl Definition {
    pub(super) fn radix(&self, table: &Table) -> Result<&[(String, usize)]> {
        if let Some(slots) = self.text.get() {
            return Ok(slots);
        }
        let mut bytes = 0;
        let mut slots = Vec::with_capacity(table.rows.len());
        for (slot, row) in table.rows.iter().enumerate() {
            match row.get(self.column) {
                Some(Value::Null) => {}
                Some(Value::Text(key)) => {
                    bytes = write::budget(
                        bytes,
                        key.len() + 2 * std::mem::size_of::<(String, usize)>(),
                    )?;
                    slots.push((key.clone(), slot));
                }
                _ => return Err(limit("invalid text partition key")),
            }
        }
        slots.sort_unstable();
        Ok(self.text.get_or_init(|| Arc::new(slots)))
    }
}

impl<'a> Probe<'a> {
    pub(in crate::sql::engine) fn is_text(&self) -> bool {
        matches!(self.key, Value::Text(_))
    }

    pub(super) fn text_probe(
        table: &'a Table,
        left: &Bound,
        right: &'a Bound,
        op: &'a str,
    ) -> Option<Self> {
        let arg = match &left.kind {
            Kind::Cast(arg, _) if arg.ty.domain_base().string_cast_type() == Type::Text => {
                arg.as_ref()
            }
            _ => left,
        };
        let (Kind::Column(column), Kind::Literal(key @ Value::Text(_))) = (&arg.kind, &right.kind)
        else {
            return None;
        };
        let index = table
            .gist_indexes
            .iter()
            .find(|i| i.partitioned && i.column == *column)?;
        Some(Self {
            index,
            key,
            op,
            distance: None,
        })
    }

    pub(in crate::sql::engine) fn text_only(
        &self,
        table: &Table,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let Value::Text(key) = self.key else {
            unreachable!()
        };
        self.text_scan(table, key, false, true, emit)
    }

    pub(super) fn text_scan(
        &self,
        table: &Table,
        key: &str,
        bitmap: bool,
        covering: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut slots = self.index.radix(table)?;
        let lower = || slots.partition_point(|(s, _)| s.as_str() < key);
        let upper = || slots.partition_point(|(s, _)| s.as_str() <= key);
        // In byte order the strings with this prefix form one interval
        // beginning at the first key greater than or equal to the prefix.
        slots = match self.op {
            "<" | "~<~" => &slots[..lower()],
            "<=" | "~<=~" => &slots[..upper()],
            ">" | "~>~" => &slots[upper()..],
            ">=" | "~>=~" => &slots[lower()..],
            "^@" => {
                let suffix = &slots[lower()..];
                &suffix[..suffix.partition_point(|(s, _)| s.starts_with(key))]
            }
            "=" => &slots[lower()..upper()],
            _ => unreachable!(),
        };
        let mut bits = if bitmap {
            vec![false; table.rows.len()]
        } else {
            Vec::new()
        };
        let mut row = if covering {
            vec![Value::Null; table.columns.len()]
        } else {
            Vec::new()
        };
        for (value, slot) in slots {
            if bitmap {
                bits[*slot] = true;
            } else if covering {
                row[self.index.column] = Value::Text(value.clone());
                if !emit(&row)? {
                    break;
                }
            } else if !emit(&table.rows[*slot])? {
                break;
            }
        }
        for (slot, found) in bits.into_iter().enumerate() {
            if found && !emit(&table.rows[slot])? {
                break;
            }
        }
        Ok(())
    }
}
