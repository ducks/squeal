use super::super::parser::{self, ExprKind};
use super::*;
use std::cmp::Ordering;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    columns: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    predicate: Option<String>,
    positions: Vec<usize>,
}

impl Definition {
    pub(super) fn build(
        name: String,
        columns: Vec<usize>,
        predicate: Option<String>,
        table: &Table,
    ) -> Result<Self> {
        let mut index = Self {
            name,
            columns,
            predicate,
            positions: Vec::new(),
        };
        index.check_columns(table)?;
        index.positions = index.matching_rows(&table.columns, &table.rows, 0)?;
        index.sort(&table.rows);
        Ok(index)
    }

    pub(super) fn bytes(&self) -> usize {
        self.name.len()
            + self.predicate.as_ref().map_or(0, String::len)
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
            if !matches!(
                key.ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Bool
                    | Type::Text
                    | Type::Varchar(_)
                    | Type::Timestamp(_)
                    | Type::Timestamptz(_)
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported ordinary btree column type",
                ));
            }
        }
        Ok(())
    }

    fn matching_rows(
        &self,
        columns: &[Column],
        rows: &[Vec<Value>],
        offset: usize,
    ) -> Result<Vec<usize>> {
        let Some(sql) = &self.predicate else {
            return Ok((offset..offset + rows.len()).collect());
        };
        if sql.is_empty() || sql.len() > 8192 || sql.contains('\0') {
            return Err(limit("invalid or oversized index predicate"));
        }
        let expr = parser::stored_expression(sql)?;
        supported(&expr, columns, 0)?;
        let predicate = bind::boolean_expr(bind::bind(&expr, columns)?)?;
        let mut positions = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if bind::evaluate(&predicate, row, &[], EvaluationContext::default())?
                == Value::Bool(true)
            {
                positions.push(offset + i);
            }
        }
        Ok(positions)
    }

    fn sort(&mut self, rows: &[Vec<Value>]) {
        self.positions
            .sort_unstable_by(|&a, &b| compare(&self.columns, rows, a, b));
    }

    // A delta carries the full index but only the new rows. Check the
    // references before projecting onto the rows available for shape validation.
    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        let total = previous + appended;
        anyhow::ensure!(
            self.positions.len() <= total
                && (self.predicate.is_some() || self.positions.len() == total),
            "invalid delta index length"
        );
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
        if self.positions.len() > rows.len()
            || rows.iter().any(|row| row.len() != table.columns.len())
            || self.positions.iter().any(|&i| i >= rows.len())
            || self
                .positions
                .windows(2)
                .any(|pair| !compare(&self.columns, rows, pair[0], pair[1]).is_lt())
        {
            return Err(limit("invalid btree index positions"));
        }
        // Strict order rules out duplicates. Verify membership separately
        // because a partial index can omit any number of rows.
        if self.predicate.is_some() {
            let expected = self.matching_rows(&table.columns, rows, 0)?;
            let mut actual = self.positions.clone();
            actual.sort_unstable();
            if expected != actual {
                return Err(limit("invalid partial index membership"));
            }
        } else if self.positions.len() != rows.len() {
            return Err(limit("incomplete btree index"));
        }
        Ok(())
    }
}

fn supported(expr: &Expr, columns: &[Column], depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(limit("index predicate depth limit exceeded"));
    }
    let child = |e: &Expr| supported(e, columns, depth + 1);
    match &expr.kind {
        ExprKind::Literal(..) => Ok(()),
        ExprKind::Column(..)
            if matches!(
                bind::bind(expr, columns)?.ty,
                Type::Bool | Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Varchar(_)
            ) =>
        {
            Ok(())
        }
        ExprKind::Is(inner, _, _, true) if matches!(inner.kind, ExprKind::Column(..)) => Ok(()),
        ExprKind::Is(inner, ..)
        | ExprKind::Not(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::UnaryPlus(inner) => child(inner),
        ExprKind::Binary(op, left, right) | ExprKind::ScalarArray(op, left, right, _)
            if matches!(
                op.as_str(),
                "and" | "or" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            child(left)?;
            child(right)
        }
        ExprKind::Coalesce(args) | ExprKind::Array(args, _) => args.iter().try_for_each(child),
        ExprKind::CurrentTimestamp(_) => Err(SqlError::new(
            "42P17",
            "index predicates require immutable expressions",
        )),
        _ => Err(SqlError::new("0A000", "unsupported index predicate")),
    }
}

pub(super) fn stage(
    table: &Table,
    rows: &[Vec<Value>],
    available: &mut usize,
) -> Result<Vec<Vec<usize>>> {
    table
        .ordered_indexes
        .iter()
        .map(|index| {
            let positions = index.matching_rows(&table.columns, rows, table.rows.len())?;
            *available = available
                .checked_sub(std::mem::size_of_val(positions.as_slice()))
                .ok_or_else(|| limit("btree position budget exceeded"))?;
            Ok(positions)
        })
        .collect()
}

pub(super) fn publish(table: &mut Table, additions: Vec<Vec<usize>>) {
    for (index, positions) in table.ordered_indexes.iter_mut().zip(additions) {
        index.positions.extend(positions);
        index.sort(&table.rows);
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

#[test]
fn partial_keys_include_only_true_rows_and_keep_key_order() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE requests (id int, status int, tokens int, feature varchar(20), created timestamp)", &mut catalog).unwrap();
    run("INSERT INTO requests VALUES (3,500,NULL,'z','2026-01-01'),(1,200,1,NULL,NULL),(4,NULL,NULL,'a','2025-01-01')", &mut catalog).unwrap();
    run("CREATE INDEX failed ON requests (id) WHERE status < 200 OR status > 299 OR (status IS NULL AND COALESCE(tokens,0) <= 0)", &mut catalog).unwrap();
    run(
        "CREATE INDEX selected ON requests (feature,id) WHERE status = ANY (ARRAY[500,503])",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE INDEX dated ON requests (created) WHERE created IS NOT NULL",
        &mut catalog,
    )
    .unwrap();
    run(
        "INSERT INTO requests VALUES (2,503,0,'b',NULL),(5,NULL,1,'z',NULL)",
        &mut catalog,
    )
    .unwrap();
    let indexes = &catalog.tables["requests"].ordered_indexes;
    assert_eq!(indexes[0].positions, [3, 0, 2]);
    assert_eq!(indexes[1].positions, [3, 0]);
    assert_eq!(indexes[2].positions, [2, 0]);
    catalog.validate().unwrap();
}

#[test]
fn partial_predicate_errors_preserve_rows_and_indexes() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE events (id int, tags int[])", &mut catalog).unwrap();
    run("CREATE INDEX ON events USING gin (tags)", &mut catalog).unwrap();
    run("CREATE INDEX ON events (id)", &mut catalog).unwrap();
    run(
        "CREATE INDEX neg ON events (id) WHERE -id > 0",
        &mut catalog,
    )
    .unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for sql in [
        "CREATE INDEX ON events (id) WHERE CURRENT_TIMESTAMP IS NULL",
        "CREATE INDEX ON events (id) WHERE $1",
        "CREATE UNIQUE INDEX ON events (id) WHERE id > 0",
        "CREATE INDEX ON events USING gin (tags) WHERE id > 0",
        "INSERT INTO events VALUES (-1,'{4}'),('-2147483648','{5}')",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn partial_position_budget_only_charges_matching_rows() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (a int)", &mut catalog).unwrap();
    run("CREATE INDEX ON items (a) WHERE a > 0", &mut catalog).unwrap();
    run("CREATE INDEX ON items (a) WHERE a < 0", &mut catalog).unwrap();
    let table = &catalog.tables["items"];
    let rows = vec![
        vec![Value::Integer(-1)],
        vec![Value::Null],
        vec![Value::Integer(0)],
        vec![Value::Integer(1)],
    ];
    let bytes = 2 * std::mem::size_of::<usize>();
    let mut available = bytes - 1;
    assert_eq!(
        stage(table, &rows, &mut available).unwrap_err().code,
        "54000"
    );
    let mut available = bytes;
    assert_eq!(
        stage(table, &rows, &mut available).unwrap(),
        [vec![3], vec![0]]
    );
    assert_eq!(available, 0);
}
