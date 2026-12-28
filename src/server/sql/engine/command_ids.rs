use super::*;
use heap::Tid;

pub(super) const CID: Type = Type::Scalar(crate::sql::discovery::Kind::Cid);

#[derive(Clone, Copy)]
pub(super) struct Header {
    inserted: Option<u32>,
    raw: u32,
}

#[derive(Clone, Default)]
pub(super) struct Commands {
    current: u32,
    pairs: BTreeMap<(u32, u32), u32>,
}

impl Table {
    pub(super) fn cid(&self, tid: Tid) -> Option<Value> {
        self.heap
            .as_ref()?
            .headers
            .get(&tid)
            .map(|h| Value::Scalar(crate::sql::discovery::Kind::Cid, h.raw.to_string()))
    }
}
impl Catalog {
    pub(in crate::sql) fn temp_command(
        &mut self,
        before: Option<&Catalog>,
        target: Option<&str>,
    ) -> Result<()> {
        let ids = &mut self.temporary.as_mut().expect("temporary state").ids;
        let cid = ids.current;
        ids.current = cid
            .checked_add(1)
            .ok_or_else(|| limit("command ID overflow"))?;
        let Some(name) = target else { return Ok(()) };
        let table = self
            .tables
            .get_mut(name)
            .ok_or_else(|| limit("missing command target"))?;
        if table.rows.is_empty() && table.heap.is_none() {
            return Ok(());
        }
        if table.heap.is_none() {
            table.heap = Some(Box::new(table.layout().into_owned()))
        }
        let layout = table.heap.as_mut().unwrap();
        let live = layout.live.iter().copied().collect::<BTreeSet<_>>();
        if let Some(old) = before
            .and_then(|c| c.tables.get(name))
            .and_then(|t| t.heap.as_ref())
        {
            for &tid in &old.live {
                if live.contains(&tid) {
                    continue;
                }
                let header = layout
                    .headers
                    .get_mut(&tid)
                    .ok_or_else(|| limit("missing temporary tuple header"))?;
                header.raw = if let Some(insert) = header.inserted {
                    let next = ids.pairs.len() as u32;
                    *ids.pairs.entry((insert, cid)).or_insert(next)
                } else {
                    cid
                };
            }
        }
        for &tid in &layout.live {
            layout.headers.entry(tid).or_insert(Header {
                inserted: Some(cid),
                raw: cid,
            });
        }
        if layout.headers.len() > MAX_TABLE_ROWS * 2
            || ids.pairs.len() > MAX_TABLE_ROWS
            || self.metadata_bytes() > MAX_BYTES
        {
            return Err(limit("temporary tuple header limit exceeded"));
        }
        Ok(())
    }
    pub(super) fn end_commands(&mut self) {
        if let Some(state) = &mut self.temporary {
            state.ids = Default::default();
        }
        for table in self.tables.values_mut() {
            if let Some(layout) = &mut table.heap {
                let live = layout.live.iter().copied().collect::<BTreeSet<_>>();
                layout.headers.retain(|tid, h| {
                    h.inserted = None;
                    live.contains(tid)
                });
            }
        }
    }
    // Rollback restores visibility, while the physical line pointers and
    // header writes on existing versions survive an aborted subtransaction.
    pub(in crate::sql) fn restore_headers(&mut self, aborted: &Catalog, ending: bool) {
        if let (Some(state), Some(other)) = (&mut self.temporary, &aborted.temporary) {
            state.ids.clone_from(&other.ids);
        }
        for (name, table) in &mut self.tables {
            if self.relation_oids.get(name) != aborted.relation_oids.get(name) {
                continue;
            }
            let Some(src) = aborted.tables.get(name).and_then(|t| t.heap.as_ref()) else {
                continue;
            };
            let mut layout = table.layout().into_owned();
            layout.inherit_tail(src);
            for tid in &layout.live {
                if let Some(header) = src.headers.get(tid) {
                    layout.headers.insert(*tid, *header);
                }
            }
            table.heap = Some(Box::new(layout));
        }
        if ending {
            self.end_commands()
        }
    }

    pub(in crate::sql) fn refresh_cids(
        &self,
        oid: u32,
        tid: usize,
        fields: &[usize],
        rows: &mut [Vec<Value>],
    ) {
        let Some(table) = self
            .relation_oids
            .iter()
            .find_map(|(name, id)| (*id == oid).then(|| self.tables.get(name)).flatten())
        else {
            return;
        };
        for row in rows {
            if let Value::Tid(b, o) = row[tid] {
                if let Some(cid) = table.cid((b, o)) {
                    for &i in fields {
                        row[i] = cid.clone();
                    }
                }
            }
        }
    }
}
impl PreparedSelect<'_> {
    pub(in crate::sql) fn cursor_headers(
        &self,
        catalog: &Catalog,
    ) -> Option<(u32, usize, Vec<usize>)> {
        let [
            SourcePlan {
                kind: SourceKind::Heap(table, name, _),
                ..
            },
        ] = self.plans.as_slice()
        else {
            return None;
        };
        if self.union.is_some()
            || !self.aggregates.is_empty()
            || self.distinct
            || !self.group_by.is_empty()
            || self.window.is_some()
        {
            return None;
        }
        let tid = table.columns.len();
        let at = self
            .projections
            .iter()
            .position(|p| matches!(p.kind,Kind::Column(i) if i==tid))?;
        let fields = self
            .projections
            .iter()
            .enumerate()
            .filter_map(|(n, p)| {
                (p.ty == CID && matches!(p.kind,Kind::Column(i) if i==tid+1)).then_some(n)
            })
            .collect::<Vec<_>>();
        (catalog.temporary.is_none() || !fields.is_empty()).then_some((
            *catalog.relation_oids.get(name)?,
            at,
            fields,
        ))
    }
}
