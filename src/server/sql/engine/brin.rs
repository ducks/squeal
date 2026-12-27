use super::*;

// The native heap is a sequence of rows, without PostgreSQL page boundaries.
const ROWS_PER_RANGE: usize = 128;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    bounds: Option<(i64, i64)>,
    has_nulls: bool,
}

impl Summary {
    fn add(&mut self, value: Option<&Value>) -> Result<()> {
        match value {
            Some(Value::Null) => self.has_nulls = true,
            Some(Value::Timestamp(t) | Value::Timestamptz(t)) => {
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
    ranges: Vec<Summary>,
}

impl Definition {
    pub(super) fn build(name: String, columns: &[usize], table: &Table) -> Result<Self> {
        let &[column] = columns else {
            return Err(SqlError::new("0A000", "BRIN requires one timestamp column"));
        };
        let mut index = Self {
            name,
            column,
            ranges: Vec::new(),
        };
        index.check_column(table)?;
        index.extend(0, &table.rows)?;
        Ok(index)
    }

    fn check_column(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored BRIN index name"));
        }
        match table.columns.get(self.column).map(|c| c.ty) {
            Some(Type::Timestamp(_) | Type::Timestamptz(_)) => Ok(()),
            Some(_) => Err(SqlError::new(
                "0A000",
                "BRIN supports only timestamp columns",
            )),
            None => Err(limit("invalid stored BRIN column")),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + std::mem::size_of_val(self.ranges.as_slice())
    }

    fn extend(&mut self, previous: usize, rows: &[Vec<Value>]) -> Result<()> {
        self.ranges.resize_with(
            (previous + rows.len()).div_ceil(ROWS_PER_RANGE),
            Summary::default,
        );
        for (offset, row) in rows.iter().enumerate() {
            self.ranges[(previous + offset) / ROWS_PER_RANGE].add(row.get(self.column))?;
        }
        Ok(())
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_column(table)?;
        if self.ranges.len() != table.rows.len().div_ceil(ROWS_PER_RANGE) {
            return Err(limit("invalid BRIN range count"));
        }
        for (range, rows) in self.ranges.iter().zip(table.rows.chunks(ROWS_PER_RANGE)) {
            let mut expected = Summary::default();
            for row in rows {
                expected.add(row.get(self.column))?;
            }
            if *range != expected {
                return Err(limit("invalid BRIN summary"));
            }
        }
        Ok(())
    }

    pub(super) fn project_delta(
        &mut self,
        previous: usize,
        rows: &[Vec<Value>],
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.ranges.len() == (previous + rows.len()).div_ceil(ROWS_PER_RANGE),
            "invalid BRIN delta range count"
        );
        // The first appended row may share a range with the predecessor. Only
        // the shape-check copy is rebased. Apply checks every original summary.
        self.ranges.clear();
        self.extend(0, rows)
            .map_err(|e| anyhow::anyhow!("{}", e.message))
    }
}

pub(super) fn stage(
    table: &Table,
    rows: &[Vec<Value>],
    available: &mut usize,
) -> Result<Vec<Definition>> {
    let total = (table.rows.len() + rows.len()).div_ceil(ROWS_PER_RANGE);
    let mut indexes = Vec::with_capacity(table.brin_indexes.len());
    for index in &table.brin_indexes {
        let growth = (total - index.ranges.len()) * std::mem::size_of::<Summary>();
        *available = available
            .checked_sub(growth)
            .ok_or_else(|| limit("BRIN summary budget exceeded"))?;
        let mut staged = index.clone();
        staged.extend(table.rows.len(), rows)?;
        indexes.push(staged);
    }
    Ok(indexes)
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
    let before = serde_json::to_vec(&catalog).unwrap();
    for suffix in [
        "(id)",
        "(ts,seen)",
        "(ts) WHERE ts IS NOT NULL",
        "(ts) WITH (pages_per_range=4)",
        "(ts timestamp_minmax_ops)",
    ] {
        let sql = format!("CREATE INDEX bad ON events USING brin {suffix}");
        assert!(run(&sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}
