use super::*;
mod bloom;
mod expression;
mod heap_aggregate;
mod inclusion;
mod minmax;
mod multi;
use crate::sql::parser::BrinClass;
pub(super) use heap_aggregate::HeapAggregate;

// Legacy timestamp indexes group by row number. Keep their serialized layout.
const ROWS_PER_RANGE: usize = 128;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<u32>,
    // Keep computing bounds as a cache, but never prune a pending group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    filters: Vec<bloom::Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extrema: Vec<minmax::Bounds>,
    bounds: Option<(i64, i64)>,
    has_nulls: bool,
}

impl Summary {
    fn add(&mut self, value: Option<&Value>) -> Result<()> {
        match value {
            Some(Value::Null) => self.has_nulls = true,
            Some(Value::Integer(t) | Value::Timestamp(t) | Value::Timestamptz(t)) => {
                let (min, max) = self.bounds.get_or_insert((*t, *t));
                *min = (*min).min(*t);
                *max = (*max).max(*t);
            }
            _ => return Err(limit("invalid BRIN row")),
        }
        Ok(())
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) column: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expression: Option<Box<expression::Key>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pages_per_range: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bloom: Vec<bloom::Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    minmax: Vec<minmax::Key>,
    ranges: Vec<Summary>,
}

impl Definition {
    pub(super) fn build(
        name: String,
        columns: &[usize],
        table: &Table,
        pages_per_range: Option<u32>,
        classes: Vec<BrinClass>,
    ) -> Result<Self> {
        if columns.is_empty()
            || columns.len() > 32
            || (!classes.is_empty() && classes.len() != columns.len())
        {
            return Err(SqlError::new(
                "0A000",
                "BRIN requires between one and 32 matching index keys",
            ));
        };
        let mut classes = classes;
        let legacy = columns.len() == 1
            && classes
                .iter()
                .all(|c| c.name.is_empty() && c.options.is_empty())
            && matches!(
                table.columns.get(columns[0]).map(|c| c.ty),
                Some(
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                )
            );
        let mut minmax = Vec::new();
        if legacy {
            classes.clear();
        } else if classes.is_empty()
            || classes.iter().any(|class| {
                class.name.is_empty()
                    || class.name.ends_with("_minmax_ops")
                    || class.name.ends_with("_minmax_multi_ops")
                    || class.name.ends_with("_inclusion_ops")
            })
        {
            for (i, &column) in columns.iter().enumerate() {
                minmax.push(minmax::Key::resolve(table, column, classes.get(i))?);
            }
            classes.clear();
        }
        let mut index = Self {
            name,
            minmax,
            column: columns[0],
            expression: None,
            pages_per_range,
            bloom: columns
                .iter()
                .zip(classes)
                .map(|(&column, class)| bloom::Key { column, class })
                .collect(),
            ranges: Vec::new(),
        };
        index.check_column(table)?;
        index.extend(0, &table.rows, index.layout(table).as_deref())?;
        Ok(index)
    }

    fn check_column(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored BRIN index name"));
        }
        if self
            .pages_per_range
            .is_some_and(|p| !(1..=131072).contains(&p))
        {
            return Err(limit("invalid BRIN page range size"));
        }
        if self.expression.is_some() {
            if !self.bloom.is_empty() || !self.minmax.is_empty() || self.column != 0 {
                return Err(limit("invalid BRIN expression key"));
            }
            return Ok(());
        }
        if !self.minmax.is_empty() {
            if !self.bloom.is_empty()
                || self.minmax.len() > 32
                || self.minmax[0].column != self.column
            {
                return Err(limit("invalid BRIN minmax keys"));
            }
            for key in &self.minmax {
                key.validate(table)?;
            }
            return Ok(());
        }
        if !self.bloom.is_empty() {
            if self.bloom.len() > 32 || self.bloom[0].column != self.column {
                return Err(limit("invalid BRIN Bloom keys"));
            }
            for key in &self.bloom {
                key.validate(table)?;
            }
            return Ok(());
        }
        match table.columns.get(self.column).map(|c| c.ty) {
            Some(
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Timestamp(_) | Type::Timestamptz(_),
            ) => Ok(()),
            Some(_) => Err(SqlError::new(
                "0A000",
                "BRIN supports only integer or timestamp columns",
            )),
            None => Err(limit("invalid stored BRIN column")),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + self
                .expression
                .as_ref()
                .map_or(0, |e| std::mem::size_of_val(e.as_ref()) + e.name.len())
            + std::mem::size_of_val(self.ranges.as_slice())
            + self.bloom.iter().map(bloom::Key::bytes).sum::<usize>()
            + std::mem::size_of_val(self.minmax.as_slice())
            + self
                .ranges
                .iter()
                .flat_map(|s| &s.extrema)
                .map(minmax::Bounds::bytes)
                .sum::<usize>()
            + self
                .ranges
                .iter()
                .flat_map(|s| &s.filters)
                .map(bloom::Filter::bytes)
                .sum::<usize>()
    }

    fn paged(&self, table: &Table) -> bool {
        self.expression.is_some()
            || !self.bloom.is_empty()
            || !self.minmax.is_empty()
            || self.pages_per_range.is_some()
            || matches!(
                table.columns[self.column].ty,
                Type::Int2 | Type::Int4 | Type::Int8
            )
    }

    fn layout<'a>(&self, table: &'a Table) -> Option<std::borrow::Cow<'a, heap::Layout>> {
        self.paged(table).then(|| table.layout())
    }

    fn group(&self, block: u32) -> u32 {
        block / self.pages_per_range.unwrap_or(128)
    }

    fn extend(
        &mut self,
        previous: usize,
        rows: &[Vec<Value>],
        layout: Option<&heap::Layout>,
    ) -> Result<()> {
        if let Some(layout) = layout {
            // TIDs can move out of logical row order after updates, and deleted
            // tuples may leave holes. Keep only groups containing live tuples.
            let tids = layout
                .live
                .get(previous..)
                .filter(|t| t.len() == rows.len())
                .ok_or_else(|| limit("invalid BRIN heap layout"))?;
            let shapes = self
                .bloom
                .iter()
                .map(|key| key.shape(self.pages_per_range.unwrap_or(128)))
                .collect::<Result<Vec<_>>>()?;
            let mut available = MAX_BYTES
                .checked_sub(self.bytes())
                .ok_or_else(|| limit("BRIN index exceeds memory budget"))?;
            for (row, &(block, _)) in rows.iter().zip(tids) {
                let group = Some(self.group(block));
                let pos = self
                    .ranges
                    .binary_search_by_key(&group, |s| s.group)
                    .unwrap_or_else(|pos| {
                        self.ranges.insert(
                            pos,
                            Summary {
                                group,
                                ..Default::default()
                            },
                        );
                        pos
                    });
                if !self.minmax.is_empty() {
                    self.ranges[pos].add_extrema(&self.minmax, row, &mut available)?;
                } else if self.bloom.is_empty() {
                    let value = self
                        .expression
                        .as_ref()
                        .map(|e| e.value.map_or(Value::Null, Value::Integer));
                    self.ranges[pos].add(value.as_ref().or_else(|| row.get(self.column)))?;
                } else {
                    let summary = &mut self.ranges[pos];
                    if summary.filters.is_empty() {
                        let extra = std::mem::size_of::<Summary>()
                            + self.bloom.len() * std::mem::size_of::<bloom::Filter>();
                        available = available
                            .checked_sub(extra)
                            .ok_or_else(|| limit("BRIN Bloom index exceeds memory budget"))?;
                        summary
                            .filters
                            .resize_with(self.bloom.len(), bloom::Filter::default);
                    }
                    for ((filter, key), shape) in
                        summary.filters.iter_mut().zip(&self.bloom).zip(&shapes)
                    {
                        filter.add(key, shape, row, &mut available)?;
                    }
                }
            }
            return Ok(());
        }
        self.ranges.resize_with(
            (previous + rows.len()).div_ceil(ROWS_PER_RANGE),
            Summary::default,
        );
        for (offset, row) in rows.iter().enumerate() {
            self.ranges[(previous + offset) / ROWS_PER_RANGE].add(row.get(self.column))?;
        }
        Ok(())
    }

    pub(super) fn rebuilt(&self, table: &Table) -> Result<Self> {
        self.check_column(table)?;
        let mut expected = Self {
            name: self.name.clone(),
            column: self.column,
            expression: self.expression.clone(),
            pages_per_range: self.pages_per_range,
            bloom: self.bloom.clone(),
            minmax: self.minmax.clone(),
            ranges: Vec::new(),
        };
        expected.extend(0, &table.rows, self.layout(table).as_deref())?;
        Ok(expected)
    }
    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        let mut expected = self.rebuilt(table)?;
        for (stored, computed) in self.ranges.iter().zip(&mut expected.ranges) {
            if computed.group.is_some() {
                computed.pending = stored.pending;
            }
        }
        if self.ranges != expected.ranges {
            return Err(limit("invalid BRIN summary"));
        }
        Ok(())
    }

    pub(super) fn project_delta(&mut self, previous: usize, table: &Table) -> anyhow::Result<()> {
        self.check_column(table)
            .map_err(|e| anyhow::anyhow!("{}", e.message))?;
        let layout = self.layout(table);
        let total = previous + table.rows.len();
        anyhow::ensure!(
            if layout.is_some() {
                self.ranges.len() <= total
            } else {
                self.ranges.len() == total.div_ceil(ROWS_PER_RANGE)
            },
            "invalid BRIN delta range count"
        );
        // Only the shape-check copy is rebased. Apply checks all summaries
        // against the reconstructed heap including the predecessor's rows.
        self.ranges.clear();
        self.extend(0, &table.rows, layout.as_deref())
            .map_err(|e| anyhow::anyhow!("{}", e.message))
    }
}

pub(super) fn stage(
    table: &Table,
    rows: &[Vec<Value>],
    available: &mut usize,
) -> Result<Vec<Definition>> {
    let mut appended = None;
    let mut indexes = Vec::with_capacity(table.brin_indexes.len());
    for index in &table.brin_indexes {
        let layout = if index.paged(table) {
            Some(&*appended.get_or_insert_with(|| {
                let mut layout = table.layout().into_owned();
                layout.append(&table.columns, rows, table.options.as_deref());
                layout
            }))
        } else {
            None
        };
        let mut staged = index.clone();
        staged.extend(table.rows.len(), rows, layout)?;
        // Building an empty index initializes its first range. Later
        // groups are invisible to pruning until summarized.
        for summary in &mut staged.ranges[index.ranges.len()..] {
            summary.pending = summary.group.is_some_and(|g| g > 0);
        }
        let growth = staged.bytes().saturating_sub(index.bytes());
        *available = available
            .checked_sub(growth)
            .ok_or_else(|| limit("BRIN summary budget exceeded"))?;
        indexes.push(staged);
    }
    Ok(indexes)
}

impl Definition {
    pub(super) fn preserve_pending(&mut self, before: &Self) {
        for summary in &mut self.ranges {
            let Some(group) = summary.group else { continue };
            summary.pending = match before
                .ranges
                .binary_search_by_key(&Some(group), |s| s.group)
            {
                Ok(pos) => before.ranges[pos].pending,
                Err(_) => group > 0,
            };
        }
    }

    fn maintain(&mut self, block: u32, remove: bool) -> i64 {
        let group = self.group(block);
        let mut changed = 0;
        for summary in &mut self.ranges {
            if (block == u32::MAX || summary.group == Some(group)) && summary.pending != remove {
                summary.pending = remove;
                changed += 1;
            }
        }
        changed
    }

    pub(super) fn vacuum(&mut self, pages: usize) {
        let per_range = self.pages_per_range.unwrap_or(128) as usize;
        for summary in &mut self.ranges {
            if summary
                .group
                .is_some_and(|g| (g as usize + 1) * per_range <= pages)
            {
                summary.pending = false;
            }
        }
    }
}

impl Catalog {
    pub(super) fn rebuild_brin_index(
        &mut self,
        name: &RelationName,
        actor: Option<u32>,
    ) -> Result<()> {
        let identity = self.relation_identity(name)?;
        if identity.kind != relation_identity::RelationKind::Index {
            return Err(SqlError::new(
                "42809",
                format!(r#""{name}" is not an index"#),
            ));
        }
        if let Some(actor) = actor {
            self.check_relation_owner(actor, &name.name, "index")?;
        }
        let (owner, pos, index) = self
            .tables
            .iter()
            .find_map(|(owner, table)| {
                let pos = table
                    .brin_indexes
                    .iter()
                    .position(|idx| idx.name == name.name)?;
                let idx = &table.brin_indexes[pos];
                Some((owner.clone(), pos, idx.rebuilt(table)))
            })
            .ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "concurrent single-index rebuild requires a BRIN index",
                )
            })?;
        let index = index?;
        self.replace_index_identity(&name.name)?;
        self.tables.get_mut(&owner).unwrap().brin_indexes[pos] = index;
        self.validate()
    }

    pub(in crate::sql) fn maintain_brin(
        &mut self,
        oid: u32,
        block: i64,
        remove: bool,
        actor: Option<u32>,
    ) -> Result<(u32, i64)> {
        let block = u32::try_from(block)
            .ok()
            .filter(|n| !remove || *n != u32::MAX)
            .ok_or_else(|| SqlError::new("22003", format!("block number out of range: {block}")))?;
        let index = self
            .relation_oids
            .iter()
            .find_map(|(n, &id)| (id == oid).then_some(n.as_str()))
            .or_else(|| crate::sql::regclass::catalog_name(oid))
            .ok_or_else(|| {
                SqlError::new("42P01", format!("could not open relation with OID {oid}"))
            })?;
        let (name, table) = self
            .tables
            .iter()
            .find(|(_, t)| t.index_names().any(|i| i == index))
            .ok_or_else(|| SqlError::new("42809", format!(r#""{index}" is not an index"#)))?;
        let pos = table
            .brin_indexes
            .iter()
            .position(|i| i.name == index)
            .ok_or_else(|| SqlError::new("42809", format!(r#""{index}" is not a BRIN index"#)))?;
        if let Some(actor) = actor {
            self.check_relation_owner(actor, index, "index")?;
        }
        if !table.brin_indexes[pos].paged(table) {
            return Err(SqlError::new(
                "0A000",
                "BRIN maintenance requires page-based summaries",
            ));
        }
        let name = name.clone();
        let table_oid = self.relation_oids[&name];
        let idx = &mut self.tables.get_mut(&name).unwrap().brin_indexes[pos];
        Ok((table_oid, idx.maintain(block, remove)))
    }
}

pub(super) struct Probe<'a> {
    pub(super) index: &'a Definition,
    candidates: Vec<bool>,
}

impl<'a> Probe<'a> {
    pub(super) fn resolve(table: &'a Table, predicate: &Bound, seqscan: bool) -> Option<Self> {
        if let Some(probe) = Self::inclusion(table, predicate, seqscan) {
            return Some(probe);
        }
        if let Some(probe) = Self::minmax(table, predicate, seqscan) {
            return Some(probe);
        }
        if let Some(probe) = Self::bloom(table, predicate, seqscan) {
            return Some(probe);
        }
        let Kind::Binary(op, left, right) = &predicate.kind else {
            return None;
        };
        let (Kind::Column(column), Kind::Literal(Value::Integer(v))) = (&left.kind, &right.kind)
        else {
            return None;
        };
        if !matches!(left.ty, Type::Int2 | Type::Int4 | Type::Int8)
            || !matches!(op.as_str(), "=" | "<" | "<=" | ">" | ">=")
        {
            return None;
        }
        let index = table.brin_indexes.iter().find(|idx| {
            idx.bloom.is_empty()
                && idx.minmax.is_empty()
                && idx.expression.is_none()
                && idx.column == *column
        })?;
        let candidates: Vec<_> = index
            .ranges
            .iter()
            .map(|range| {
                range.pending
                    || range.bounds.is_some_and(|(min, max)| match op.as_str() {
                        "=" => min <= *v && *v <= max,
                        "<" => min < *v,
                        "<=" => min <= *v,
                        ">" => max > *v,
                        ">=" => max >= *v,
                        _ => unreachable!(),
                    })
            })
            .collect();
        Self::choose(index, candidates, seqscan)
    }

    fn choose(index: &'a Definition, candidates: Vec<bool>, seqscan: bool) -> Option<Self> {
        // Favor a sequential scan when at least half the ranges need rechecks.
        if seqscan && candidates.iter().filter(|&&x| x).count() * 2 >= candidates.len() {
            return None;
        }
        Some(Self { index, candidates })
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        context: EvaluationContext,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        self.scan_blocks(table, context, &mut |_, row| emit(row))
    }
    pub(super) fn scan_blocks(
        &self,
        table: &Table,
        context: EvaluationContext,
        emit: &mut dyn FnMut(u32, &[Value]) -> Result<bool>,
    ) -> Result<()> {
        let layout = table.layout();
        for (row, &(block, _)) in table.rows.iter().zip(&layout.live) {
            context.check_timeout()?;
            let group = Some(self.index.group(block));
            let pos = self
                .index
                .ranges
                .binary_search_by_key(&group, |s| s.group)
                .map_err(|_| limit("missing BRIN summary"))?;
            if self.candidates[pos] && !emit(block, row)? {
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn range_growth_is_budgeted_before_publication() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE events (ts timestamp)", &mut catalog).unwrap();
    run("CREATE INDEX ON events USING brin (ts)", &mut catalog).unwrap();
    run("INSERT INTO events VALUES ('epoch')", &mut catalog).unwrap();
    let table = &catalog.tables["events"];
    let mut rows = vec![vec![Value::Null]; ROWS_PER_RANGE - 1];
    let mut available = 0;
    let filled = stage(table, &rows, &mut available).unwrap();
    assert!(filled[0].ranges[0].has_nulls);
    rows.push(vec![Value::Timestamp(42)]);
    assert!(matches!(stage(table, &rows, &mut available), Err(e) if e.code == "54000"));
    assert!(!table.brin_indexes[0].ranges[0].has_nulls);
    available = std::mem::size_of::<Summary>();
    let grown = stage(table, &rows, &mut available).unwrap();
    assert_eq!(available, 0);
    assert_eq!(grown[0].ranges[1].bounds, Some((42, 42)));
}

#[test]
fn unsupported_brin_definitions_leave_no_index() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE events (id int, ts timestamp, seen timestamptz)",
        &mut catalog,
    )
    .unwrap();
    for (i, suffix) in ["(id,ts)", "(ts,seen)", "(ts timestamp_minmax_ops)"]
        .iter()
        .enumerate()
    {
        let sql = format!("CREATE INDEX valid{i} ON events USING brin {suffix}");
        run(&sql, &mut catalog).unwrap();
    }
    let before = serde_json::to_vec(&catalog).unwrap();
    for suffix in [
        "(id,ts int4_minmax_ops)",
        "(ts,seen missing_ops)",
        "(ts) WHERE ts IS NOT NULL",
        "(ts) WITH (pages_per_range=0)",
        "(ts timestamp_minmax_ops(bad=1))",
    ] {
        let sql = format!("CREATE INDEX bad ON events USING brin {suffix}");
        assert!(run(&sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn page_ranges_reject_invalid_summaries_after_delta_application() {
    use crate::sql::run;
    let mut before = Catalog::default();
    run(
        "CREATE TABLE entries (n integer) WITH (fillfactor=10)",
        &mut before,
    )
    .unwrap();
    run(
        "CREATE INDEX small ON entries USING brin(n) WITH (pages_per_range=2)",
        &mut before,
    )
    .unwrap();
    run(
        "INSERT INTO entries SELECT x FROM generate_series(1,80) t(x)",
        &mut before,
    )
    .unwrap();
    let mut catalog = before.clone();
    run(
        "INSERT INTO entries VALUES (NULL), (80), (1900)",
        &mut catalog,
    )
    .unwrap();
    let table = &catalog.tables["entries"];
    let index = &table.brin_indexes[0];
    let ranges = &index.ranges;
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].bounds, Some((1, 44)));
    assert_eq!(ranges[1].bounds, Some((45, 1900)));
    assert!(ranges[1].has_nulls);
    catalog.delta_from(&before, 1).apply(&before).unwrap();
    for corrupt in 0..4 {
        let mut broken = catalog.clone();
        let index = &mut broken.tables.get_mut("entries").unwrap().brin_indexes[0];
        match corrupt {
            0 => index.ranges[0].bounds = Some((0, 44)),
            1 => index.ranges[1].group = Some(0),
            2 => index.ranges[1].has_nulls = false,
            _ => index.pages_per_range = Some(0),
        }
        assert!(broken.validate().is_err());
        assert!(broken.delta_from(&before, 1).apply(&before).is_err());
    }
}
