use super::*;

impl Definition {
    pub(super) fn keys(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.other.get().into_iter().flat_map(|v| v.iter()))
    }

    pub(super) fn validate_extra(&self, table: &Table) -> Result<()> {
        if self.additional.is_empty() {
            return Ok(());
        }
        let mut ids = BTreeSet::new();
        if self.partitioned
            || self.exclusion
            || !self.include.is_empty()
            || self.additional.len() >= 32
            || !std::iter::once(&self.column)
                .chain(&self.additional)
                .all(|&i| {
                    ids.insert(i)
                        && table.columns.get(i).is_some_and(|c| {
                            matches!(c.ty, POINT | Type::Scalar(BoxType | Circle | Polygon))
                        })
                })
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported multicolumn GiST definition",
            ));
        }
        if self.other.get().is_none() {
            let mut keys = Vec::new();
            for &column in &self.additional {
                let mut key = self.clone();
                key.invalidate();
                key.additional.clear();
                key.column = column;
                key.validate(table)?;
                keys.push(key);
            }
            self.other.get_or_init(|| Arc::new(keys));
        }
        Ok(())
    }

    pub(super) fn extra_bytes(&self, rows: usize) -> usize {
        self.additional.len() * std::mem::size_of::<usize>()
            + self
                .other
                .get()
                .map_or(0, |keys| keys.iter().map(|key| key.bytes(rows)).sum())
    }
}
