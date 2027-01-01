use super::*;
use crate::sql::parser::ExprKind;

#[derive(Clone, Copy)]
pub(crate) struct Resolver<'a>(
    pub(super) &'a Catalog,
    pub(super) &'a std::sync::atomic::AtomicUsize,
);
impl std::fmt::Debug for Resolver<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("tuple lookup")
    }
}
impl Resolver<'_> {
    fn charge(self, n: usize) -> Result<()> {
        if self
            .1
            .fetch_add(n, std::sync::atomic::Ordering::Relaxed)
            .saturating_add(n)
            > 4_000_000
        {
            return Err(limit("currtid2 tuple lookup work limit exceeded"));
        }
        Ok(())
    }

    pub(in crate::sql) fn get(
        self,
        name: &str,
        tid: heap::Tid,
        path: crate::sql::SearchPath,
    ) -> Result<Value> {
        let mut parts = crate::sql::regproc::identifiers(name)?;
        if parts.len() > 2 {
            return Err(SqlError::new(
                "0A000",
                "database-qualified names are unsupported",
            ));
        }
        let relation = parts
            .pop()
            .ok_or_else(|| SqlError::new("42602", "invalid name syntax"))?;
        let mut name = RelationName::new(parts.pop(), relation);
        let catalog = self.0;
        if !path.public_visible(name.schema.as_deref()) {
            return Err(SqlError::new(
                "42P01",
                format!("relation \"{name}\" does not exist"),
            ));
        }
        for _ in 0..32 {
            let invalid = || {
                SqlError::new(
                    "22023",
                    format!(
                        "tid ({}, {}) is not valid for relation \"{}\"",
                        tid.0, tid.1, name.name
                    ),
                )
            };
            let unsupported = |msg: &str| SqlError::new("0A000", msg);
            match catalog.relation_identity(&name)?.kind {
                relation_identity::RelationKind::Table => {
                    if catalog.partitioned(&name.name) {
                        return Err(unsupported(&format!(
                            "cannot look at latest visible tid for relation \"public.{}\"",
                            name.name
                        )));
                    }
                    let table = catalog
                        .tables
                        .get(&name.name)
                        .ok_or_else(|| unsupported("currtid2 on system catalogs is unsupported"))?;
                    self.charge(
                        table.rows.len() + table.heap.as_ref().map_or(0, |h| h.links.len()),
                    )?;
                    return table.layout().latest(tid).ok_or_else(invalid);
                }
                relation_identity::RelationKind::Foreign => {
                    return Err(unsupported("foreign tables have no local row identity"));
                }
                relation_identity::RelationKind::Sequence => {
                    if tid.1 == 0 || tid.0 != 0 {
                        return Err(invalid());
                    }
                    return Ok(Value::Tid(tid.0, tid.1));
                }
                relation_identity::RelationKind::Index => {
                    return Err(SqlError::new(
                        "42809",
                        format!("cannot open relation \"{}\"", name.name),
                    )
                    .detail("This operation is not supported for indexes."));
                }
                relation_identity::RelationKind::View => {
                    let stored = catalog
                        .views
                        .get(&name.name)
                        .ok_or_else(|| unsupported("currtid2 on system views is unsupported"))?;
                    self.charge(stored.len())?;
                    let view = view_query::StoredQuery::decode(stored.as_bytes())?;
                    let Some((index, column)) = view
                        .columns()
                        .iter()
                        .enumerate()
                        .find(|(_, c)| c.name == "ctid")
                    else {
                        return Err(unsupported("currtid cannot handle views with no CTID"));
                    };
                    if column.ty != crate::sql::tid::TYPE {
                        return Err(unsupported("ctid isn't of type TID"));
                    }
                    let query = view.resolved_query(catalog)?;
                    let [Source::Table(base, _) | Source::Only(base, _)] = query.sources.as_slice()
                    else {
                        return Err(unsupported("currtid cannot handle this view"));
                    };
                    if !matches!(query.items.get(index),Some(Item::Expr(Expr{kind:ExprKind::Column(_,c),..},_)) if c=="ctid")
                    {
                        return Err(unsupported("currtid cannot handle this view"));
                    }
                    name = base.clone();
                }
            }
        }
        Err(limit("currtid2 view nesting limit exceeded"))
    }
}
