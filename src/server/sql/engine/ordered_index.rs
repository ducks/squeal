use super::*;
use std::cmp::Ordering;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    columns: Vec<usize>,
    positions: Vec<usize>,
}

impl Definition {
    pub(super) fn build(name: String, columns: Vec<usize>, table: &Table) -> Result<Self> {
        let mut index = Self {
            name,
            columns,
            positions: Vec::new(),
        };
        index.check_columns(table)?;
        index.rebuild(&table.rows);
        Ok(index)
    }

    pub(super) fn bytes(&self) -> usize {
        self.name.len()
            + (self.columns.len() + self.positions.len()) * std::mem::size_of::<usize>()
            + std::mem::size_of::<Self>()
    }

    fn check_columns(&self, table: &Table) -> Result<()> {
        if self.name.is_empty()
            || self.name.len() > 63
            || self.name.contains('\0')
            || !(1..=32).contains(&self.columns.len())
        {
            return Err(limit("invalid btree index definition"));
        }
        for &column in &self.columns {
            let key = table
                .columns
                .get(column)
                .ok_or_else(|| limit("invalid btree index column"))?;
            if !matches!(key.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Bool) {
                return Err(SqlError::new(
                    "0A000",
                    "ordinary btree indexes require integer or boolean columns",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn rebuild(&mut self, rows: &[Vec<Value>]) {
        self.positions = (0..rows.len()).collect();
        self.positions
            .sort_unstable_by(|&a, &b| compare(&self.columns, rows, a, b));
    }

    // A delta carries the full index but only the new rows. Check the
    // permutation before projecting onto the rows available for shape validation.
    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        let total = previous + appended;
        anyhow::ensure!(self.positions.len() == total, "invalid delta index length");
        let mut seen = vec![false; total];
        for &position in &self.positions {
            anyhow::ensure!(
                position < total && !seen[position],
                "invalid delta index position"
            );
            seen[position] = true;
        }
        self.positions.retain_mut(|position| {
            if *position < previous {
                return false;
            }
            *position -= previous;
            true
        });
        Ok(())
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_columns(table)?;
        let rows = &table.rows;
        // Strict order with a position tie breaker rules out repeats. Equal
        // cardinality and in-range positions then guarantee complete coverage.
        if self.positions.len() != rows.len()
            || rows.iter().any(|row| row.len() != table.columns.len())
            || self.positions.iter().any(|&i| i >= rows.len())
            || self
                .positions
                .windows(2)
                .any(|pair| !compare(&self.columns, rows, pair[0], pair[1]).is_lt())
        {
            return Err(limit("invalid btree index positions"));
        }
        Ok(())
    }
}

fn compare(columns: &[usize], rows: &[Vec<Value>], a: usize, b: usize) -> Ordering {
    for &column in columns {
        let (left, right) = (&rows[a][column], &rows[b][column]);
        let order = matches!(left, Value::Null)
            .cmp(&matches!(right, Value::Null))
            .then_with(|| left.cmp(right));
        if !order.is_eq() {
            return order;
        }
    }
    a.cmp(&b)
}

#[test]
fn ordinary_keys_keep_duplicates_and_nulls_in_order() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (a bool, b int)", &mut catalog).unwrap();
    run(
        "INSERT INTO items VALUES (true,1),(false,NULL),(false,-1),(NULL,0)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON items USING btree (a,b)", &mut catalog).unwrap();
    run(
        "INSERT INTO items VALUES (false,-1),(false,3)",
        &mut catalog,
    )
    .unwrap();
    let mut stored: Catalog =
        serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    stored.validate().unwrap();
    let index = &stored.tables["items"].ordered_indexes[0];
    assert_eq!(index.positions, [2, 4, 5, 1, 0, 3]);
    for bad in [
        vec![2, 4, 5, 1, 0],
        vec![2, 2, 5, 1, 0, 3],
        vec![2, 4, 5, 1, 0, 6],
        vec![4, 2, 5, 1, 0, 3],
    ] {
        stored.tables.get_mut("items").unwrap().ordered_indexes[0].positions = bad;
        assert!(stored.validate().is_err());
    }
    run("DROP TABLE items", &mut catalog).unwrap();
    assert!(!catalog.relation_oids.contains_key("items_a_b_idx"));
}
