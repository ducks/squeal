//! Per-key lexeme signatures are derived from each immutable heap snapshot.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

impl Definition {
    pub(in crate::sql::engine) fn signature_key(&self, position: usize, mut key: String) -> String {
        if let Some(Some(length)) = self.lengths.get(position) {
            key.push_str(&format!(" tsvector_ops (siglen='{length}')"));
        }
        key
    }

    pub(super) fn validate_signatures(&self, table: &Table) -> Result<()> {
        if self.partitioned
            || self.exclusion
            || self.range_offset.is_some()
            || self.overlap.is_some()
            || !self.include.is_empty()
            || self.additional.len() >= 32
            || self.lengths.len() > self.additional.len() + 1
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported text search GiST definition",
            ));
        }
        let mut keys = Vec::new();
        let mut width = 0;
        for (position, column) in std::iter::once(&self.column)
            .chain(&self.additional)
            .enumerate()
        {
            if table
                .columns
                .get(*column)
                .is_none_or(|c| c.ty != Type::TsVector)
            {
                return Err(SqlError::new(
                    "42804",
                    "tsvector_ops requires a tsvector column",
                ));
            }
            let bytes = usize::from(self.lengths.get(position).copied().flatten().unwrap_or(124));
            if !(1..=2024).contains(&bytes) {
                return Err(limit("invalid text search signature length"));
            }
            keys.push((*column, width, bytes));
            width += bytes;
        }
        if self.signatures.get().is_some() {
            return Ok(());
        }
        let size = width.saturating_mul(table.rows.len());
        if size > MAX_CATALOG_BYTES {
            return Err(limit("GiST signatures exceed catalog limit"));
        }
        let mut data = vec![0; size];
        for (row, chunk) in table.rows.iter().zip(data.chunks_exact_mut(width)) {
            for &(column, start, bytes) in &keys {
                if let Value::TsVector(vector) = &row[column] {
                    for lexeme in vector.lexemes() {
                        let mut hasher = DefaultHasher::new();
                        lexeme.hash(&mut hasher);
                        let bit = hasher.finish() as usize % (bytes * 8);
                        chunk[start + bit / 8] |= 1 << (bit % 8);
                    }
                }
            }
        }
        self.signatures.get_or_init(|| Arc::new(data));
        Ok(())
    }
}
