//! Overflow relation metadata for the pinned 8 KiB, UTF-8 heap layout.
use super::*;
use crate::sql::discovery::Kind as Scalar;

// Four tuples share a page after the 24-byte header and four line pointers.
// MaximumBytesPerTuple rounds the result down to an eight-byte boundary.
pub(super) const THRESHOLD: usize = ((8192 - 24 - 4 * 4) / 4) & !7;

pub(super) fn storage(ty: Type) -> u8 {
    match ty.domain_base() {
        Type::TsQuery | Type::Scalar(Scalar::Int2Vector | Scalar::OidVector) => b'p',
        Type::Inet | Type::Scalar(Scalar::Cidr) | Type::Numeric | Type::NumericModified { .. } => {
            b'm'
        }
        ty if crate::sql::base::column_size(ty) == -1 => b'x',
        _ => b'p',
    }
}

pub(super) fn compressible(ty: Type) -> bool {
    matches!(
        ty.domain_base(),
        Type::Text | Type::Varchar(_) | Type::Bytea
    )
}
pub(super) fn pglz(ty: Type, method: &str) -> Result<bool> {
    if !compressible(ty) {
        return Err(SqlError::new(
            "0A000",
            format!(
                "column data type {} does not support compression",
                ty.display_name()
            ),
        ));
    }
    match method {
        "pglz" => Ok(true),
        "default" => Ok(false),
        "lz4" => Err(
            SqlError::new("0A000", "compression method lz4 not supported")
                .detail("This functionality requires the server to be built with lz4 support."),
        ),
        _ => Err(SqlError::new(
            "22023",
            format!("invalid compression method \"{method}\""),
        )),
    }
}

fn alignment(ty: Type) -> usize {
    match ty {
        Type::Name | Type::Uuid | Type::Bool | Type::Char => 1,
        Type::Int2 | Type::Scalar(Scalar::Tid) => 2,
        Type::Scalar(Scalar::Macaddr8) => 4,
        ty if ty.size() >= 8 => 8,
        _ => 4,
    }
}

fn maximum(ty: Type) -> Option<usize> {
    match ty {
        Type::Character(n) | Type::Varchar(Some(n)) => Some(4 + 4 * n as usize),
        Type::Bit(Some(n)) | Type::Varbit(Some(n)) => Some(8 + (n as usize).div_ceil(8)),
        Type::NumericModified { precision, .. } => Some(8 + 2 * ((usize::from(precision) + 6) / 4)),
        ty => usize::try_from(crate::sql::base::column_size(ty)).ok(),
    }
}

fn needed(columns: &[Column], defaults: &BTreeMap<usize, defaults::StoredDefault>) -> bool {
    let mut toastable = false;
    let mut unknown = false;
    let mut width = 0usize;
    for (i, column) in columns.iter().enumerate() {
        if matches!(
            defaults.get(&i).and_then(|d| d.generation.as_ref()),
            Some(Generation::Virtual(_))
        ) {
            continue;
        }
        let ty = column.ty.domain_base();
        toastable |= storage(ty) != b'p';
        if let Some(size) = maximum(ty) {
            width = width.next_multiple_of(alignment(ty)) + size;
        } else {
            unknown = true;
        }
    }
    let header = (23 + columns.len().div_ceil(8)).next_multiple_of(8);
    toastable && (unknown || header + width.next_multiple_of(8) > THRESHOLD)
}

impl Catalog {
    pub(super) fn reserve_heap(
        &mut self,
        name: &str,
        columns: &[Column],
        defaults: &BTreeMap<usize, defaults::StoredDefault>,
        bytes: usize,
    ) -> Result<(u32, Option<Box<reloptions::Storage>>)> {
        if self.partitioned(name) || !needed(columns, defaults) {
            return Ok((self.reserve_relation_oid()?, None));
        }
        // Reserve room for the heap, its TOAST relation and chunk index.
        if self
            .next_relation_oid
            .is_some_and(|next| next > u64::from(u32::MAX) - 2)
        {
            return Err(limit("relation OID space exhausted"));
        }
        if bytes.saturating_add(size_of::<reloptions::Storage>()) > MAX_CATALOG_BYTES {
            return Err(limit("volatile catalog memory limit exceeded"));
        }
        let oid = self.reserve_relation_oid()?;
        let options = reloptions::Storage {
            toast_oid: Some(self.reserve_relation_oid()?),
            toast_index: Some(self.reserve_relation_oid()?),
            ..Default::default()
        };
        Ok((oid, Some(Box::new(options))))
    }

    // Existing links survive schema changes, even when a later DROP COLUMN
    // removes the last variable-width attribute.
    pub(super) fn ensure_toast(&mut self, name: &str) -> Result<()> {
        let table = self
            .tables
            .get(name)
            .ok_or_else(|| limit("missing relation for TOAST metadata"))?;
        if self.partitioned(name)
            || table.options.as_ref().and_then(|o| o.toast_oid).is_some()
            || !needed(&table.columns, &table.defaults)
        {
            return Ok(());
        }
        let oid = self.reserve_relation_oid()?;
        let index = self.reserve_relation_oid()?;
        let storage = self
            .tables
            .get_mut(name)
            .unwrap()
            .options
            .get_or_insert_with(Default::default);
        storage.toast_oid = Some(oid);
        storage.toast_index = Some(index);
        self.class_catalog.take();
        Ok(())
    }

    pub(in crate::sql) fn migrate_toast(&mut self) -> Result<bool> {
        let before = self.next_relation_oid;
        for name in self.tables.keys().cloned().collect::<Vec<_>>() {
            self.ensure_toast(&name)?;
            if self.tables[&name]
                .options
                .as_ref()
                .is_some_and(|s| s.toast_oid.is_some() && s.toast_index.is_none())
            {
                let index = self.reserve_relation_oid()?;
                self.tables
                    .get_mut(&name)
                    .unwrap()
                    .options
                    .as_mut()
                    .unwrap()
                    .toast_index = Some(index);
                self.class_catalog.take();
                self.column_catalogs = Default::default();
            }
        }
        if before == self.next_relation_oid {
            return Ok(false);
        }
        self.validate()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn migrate_missing_links_once_and_reject_duplicate_identities() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE documents (body text)", &mut catalog).unwrap();
        let heap = catalog.relation_oids["documents"];
        catalog.tables.get_mut("documents").unwrap().options = None;
        assert!(catalog.migrate_toast().unwrap());
        let next = catalog.next_relation_oid;
        assert!(!catalog.migrate_toast().unwrap());
        assert_eq!(catalog.next_relation_oid, next);
        let storage = catalog
            .tables
            .get_mut("documents")
            .unwrap()
            .options
            .as_mut()
            .unwrap();
        assert_ne!(storage.toast_oid.unwrap(), heap);
        storage.toast_index = None;
        assert!(catalog.migrate_toast().unwrap());
        let storage = catalog
            .tables
            .get_mut("documents")
            .unwrap()
            .options
            .as_mut()
            .unwrap();
        assert_ne!(storage.toast_index.unwrap(), storage.toast_oid.unwrap());
        storage.toast_index = storage.toast_oid;
        assert!(catalog.validate().is_err());
    }

    #[test]
    fn one_remaining_oid_cannot_create_a_heap_and_its_toast_link() {
        let mut catalog = Catalog {
            next_relation_oid: Some(u64::from(u32::MAX)),
            ..Default::default()
        };
        let error = run("CREATE TABLE documents (body text)", &mut catalog)
            .err()
            .unwrap();
        assert_eq!(error.code, "54000");
        assert_eq!(catalog.next_relation_oid, Some(u64::from(u32::MAX)));
        assert!(catalog.tables.is_empty());
        assert!(catalog.relation_oids.is_empty());
    }
}
