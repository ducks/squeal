use super::*;
use crate::sql::inet::Inet;

// GiST pages summarize ordered key ranges. SP-GiST divides the address
// space by radix first, with a separate bucket for shorter prefixes.
#[derive(Default)]
pub(super) struct Network {
    keys: Vec<(Inet, usize)>,
    pages: Vec<(Inet, Inet, usize, usize)>,
}
impl Network {
    fn build(table: &Table, column: usize, partitioned: bool) -> Result<Self> {
        let mut tuples = Vec::new();
        for (slot, row) in table.rows.iter().enumerate() {
            match row.get(column) {
                Some(Value::Inet(key)) if key.valid() => tuples.push((*key, slot)),
                Some(Value::Null) => {}
                _ => return Err(limit("invalid network index entry")),
            }
        }
        tuples.sort_unstable();
        let mut index = Self {
            keys: tuples,
            pages: vec![],
        };
        if partitioned {
            let split = index.keys.partition_point(|(ip, _)| ip.width() == 32);
            index.partition(0, split, 0);
            index.partition(split, index.keys.len(), 0);
        } else {
            index.pack(0, index.keys.len())
        }
        Ok(index)
    }
    fn pack(&mut self, start: usize, end: usize) {
        for i in (start..end).step_by(FANOUT) {
            let j = (i + FANOUT).min(end);
            self.pages.push((self.keys[i].0, self.keys[j - 1].0, i, j))
        }
    }
    fn partition(&mut self, start: usize, end: usize, depth: u8) {
        if end - start <= FANOUT || depth >= self.keys[start].0.width() {
            return self.pack(start, end);
        }
        // Full traversal depth is limited by the family width (32 or 128).
        let mut i = start;
        while i < end && self.keys[i].0.masklen() <= depth {
            i += 1
        }
        self.pack(start, i);
        let j = i + self.keys[i..end].partition_point(|(ip, _)| !ip.bit(depth));
        self.partition(i, j, depth + 1);
        self.partition(j, end, depth + 1);
    }
}
impl Definition {
    pub(super) fn network(&self, table: &Table) -> Result<&Network> {
        if let Some(n) = self.network.get() {
            return Ok(n);
        }
        let n = Network::build(table, self.column, self.partitioned)?;
        Ok(self.network.get_or_init(|| Arc::new(n)))
    }
}
impl Probe<'_> {
    pub(in crate::sql::engine) fn network_column(&self) -> Option<usize> {
        matches!(self.key, Value::Inet(_)).then_some(self.index.column)
    }
    pub(in crate::sql::engine) fn network_scan(
        &self,
        table: &Table,
        covering: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let Value::Inet(key) = self.key else {
            return Err(limit("invalid network probe"));
        };
        let tree = self.index.network(table)?;
        let lo = key.network();
        let hi = key.broadcast().host();
        let start = tree.pages.partition_point(|(_, upper, _, _)| *upper < lo);
        let mut row = vec![Value::Null; table.columns.len()];
        for &(lower, _, i, j) in &tree.pages[start..] {
            if lower > hi {
                break;
            }
            for &(addr, pos) in &tree.keys[i..j] {
                if !addr.contained_by(*key) || self.op == "<<" && addr.masklen() == key.masklen() {
                    continue;
                }
                let tuple = if covering {
                    row[self.index.column] = Value::Inet(addr);
                    &row
                } else {
                    &table.rows[pos]
                };
                if !emit(tuple)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
