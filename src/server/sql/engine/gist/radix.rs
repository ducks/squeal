// Store the leaves in byte order. A prefix then occupies one contiguous
// range, with child boundaries located by the next differing byte.
use super::*;

impl Definition {
    pub(super) fn radix(&self, table: &Table) -> Result<&[usize]> {
        if let Some(slots) = self.text.get() {
            return Ok(slots);
        }
        let mut slots = Vec::with_capacity(table.rows.len());
        for (slot, row) in table.rows.iter().enumerate() {
            match row.get(self.column) {
                Some(Value::Null) => {}
                Some(Value::Text(_)) => slots.push(slot),
                _ => return Err(limit("invalid text partition key")),
            }
        }
        slots.sort_unstable_by_key(|&slot| (&table.rows[slot][self.column], slot));
        Ok(self.text.get_or_init(|| Arc::new(slots)))
    }
}

impl<'a> Probe<'a> {
    pub(in crate::sql::engine) fn is_text(&self) -> bool {
        matches!(self.key, Value::Text(_))
    }

    pub(super) fn text_probe(table: &'a Table, left: &Bound, right: &'a Bound) -> Option<Self> {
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
            op: "=",
            distance: None,
        })
    }

    pub(super) fn text_scan(
        &self,
        table: &Table,
        key: &str,
        bitmap: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut slots = self.index.radix(table)?;
        let bytes = |slot: usize| match &table.rows[slot][self.index.column] {
            Value::Text(s) => s.as_bytes(),
            _ => unreachable!("validated text index"),
        };
        let mut depth = 0;
        while slots.len() > self.index.leaf_capacity() {
            let first = bytes(slots[0]);
            let last = bytes(slots[slots.len() - 1]);
            // Skip a shared prefix even for keys much longer than the leaf size.
            while first.get(depth) == last.get(depth) && depth < first.len() {
                if key.as_bytes().get(depth) != first.get(depth) {
                    return Ok(());
                }
                depth += 1;
            }
            if depth == last.len() {
                break;
            }
            let target = key.as_bytes().get(depth);
            let start = slots.partition_point(|&slot| bytes(slot).get(depth) < target);
            slots = &slots[start..];
            slots = &slots[..slots.partition_point(|&slot| bytes(slot).get(depth) == target)];
            if target.is_none() {
                break;
            }
            depth += 1;
        }
        let mut bits = if bitmap {
            vec![false; table.rows.len()]
        } else {
            Vec::new()
        };
        for &slot in slots {
            if key.as_bytes() == bytes(slot) {
                if bitmap {
                    bits[slot] = true;
                } else if !emit(&table.rows[slot])? {
                    break;
                }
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
