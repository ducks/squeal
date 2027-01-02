use super::*;
use crate::sql::int4range::{self, Int4MultiRange, Int4Range, multirange::Op as Multi};
use crate::sql::ranges::calls::Op;

pub(in crate::sql::engine) const NUMERIC: Type = Type::Range(crate::sql::ranges::Kind::Numeric);

pub(super) struct Numeric {
    entries: Vec<(Value, usize)>,
    pages: Vec<Value>,
    pub(super) bytes: usize,
}
impl Numeric {
    pub(super) fn build(table: &Table, column: usize) -> Result<Self> {
        let mut entries: Vec<_> = table
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row[column] != Value::Null)
            .map(|(i, row)| (row[column].clone(), i))
            .collect();
        entries.sort_unstable();
        let pages = entries
            .chunks(FANOUT)
            .map(|page| {
                page[1..]
                    .iter()
                    .try_fold(page[0].0.clone(), |envelope, (r, _)| {
                        Op::Merge.evaluate(&[envelope, r.clone()], NUMERIC)
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        let bytes = entries
            .iter()
            .map(|(r, _)| r.bytes() + std::mem::size_of::<(Value, usize)>())
            .chain(
                pages
                    .iter()
                    .map(|p| p.bytes() + std::mem::size_of::<Value>()),
            )
            .sum();
        Ok(Self {
            entries,
            pages,
            bytes,
        })
    }
}

pub(in crate::sql::engine) fn covers(p: &Bound, column: usize) -> bool {
    match &p.kind {
        Kind::Column(i) => *i == column,
        Kind::Literal(_) => true,
        Kind::Cast(a, _) => covers(a, column),
        Kind::Binary(_, a, b) => covers(a, column) && covers(b, column),
        Kind::RangeCall(Op::Lower | Op::Upper, args)
        | Kind::Identifier(crate::sql::functions::Function::Repeat, args, _) => {
            args.iter().all(|a| covers(a, column))
        }
        _ => false,
    }
}

const INF: f64 = f64::INFINITY;
const NEG: f64 = f64::NEG_INFINITY;

// Every int4 endpoint is exactly representable. Empty is beyond both
// finite axes in the direction that makes it a subset of every interval.
fn coordinates(range: Int4Range) -> [f64; 2] {
    match range.endpoints() {
        None => [INF, NEG],
        Some((lo, hi)) => [lo.map_or(NEG, f64::from), hi.map_or(INF, f64::from)],
    }
}

pub(super) fn point(range: Int4Range) -> Rect {
    [coordinates(range); 2]
}

// A multirange key stores only its outer bounds. Every candidate is
// rechecked against the original row, including gaps and empty values.
pub(super) fn multi_point(m: &Int4MultiRange) -> Rect {
    let parts = m.parts();
    let xy = match (parts.first(), parts.last()) {
        (Some(first), Some(last)) => [coordinates(*first)[0], coordinates(*last)[1]],
        _ => [INF, NEG],
    };
    [xy; 2]
}

pub(super) fn window(op: &str, key: &Value) -> Result<Option<Rect>> {
    let [lo, hi] = match key {
        Value::Null => return Ok(None),
        Value::Int4Range(r) => coordinates(*r),
        Value::Integer(n) => [*n as f64, *n as f64 + 1.0],
        Value::Int4MultiRange(m) => multi_point(m)[0],
        _ => return Err(limit("invalid integer range scan key")),
    };
    // The heap predicate checks strict edges, empty tuples and multirange gaps.
    Ok(Some(match op {
        "=" => [[lo, hi]; 2],
        "@>" => [[NEG, hi], [lo, INF]],
        "<@" => [[lo, NEG], [INF, hi]],
        _ if lo > hi => return Ok(None),
        "&&" | "-|-" => [[NEG, lo], [hi, INF]],
        "<<" => [[NEG, NEG], [INF, lo]],
        ">>" => [[hi, NEG], [INF, INF]],
        "&<" => [[NEG, NEG], [INF, hi]],
        "&>" => [[lo, NEG], [INF, INF]],
        _ => return Err(limit("invalid integer range scan strategy")),
    }))
}

pub(in crate::sql::engine) fn condition(term: &Bound) -> Option<(&'static str, &Bound, &Bound)> {
    let (symbol, args) = match &term.kind {
        Kind::Binary(op, a, b)
            if op == "=" && matches!(a.ty, Type::Int4Range | Type::Int4MultiRange) =>
        {
            return Some(("=", a, b));
        }
        Kind::RangeCall(op, args) => (
            match op {
                Op::Contains | Op::ContainsElement => "@>",
                Op::Contained => "<@",
                Op::Overlap => "&&",
                Op::Before => "<<",
                Op::After => ">>",
                Op::OverLeft => "&<",
                Op::OverRight => "&>",
                Op::Adjacent => "-|-",
                _ => return None,
            },
            args,
        ),
        Kind::MultiRange(op, args) => (
            match op {
                Multi::Contains => "@>",
                Multi::Contained => "<@",
                Multi::Overlap => "&&",
                Multi::Before => "<<",
                Multi::After => ">>",
                Multi::OverLeft => "&<",
                Multi::OverRight => "&>",
                Multi::Adjacent => "-|-",
                Multi::Construct => return None,
            },
            args,
        ),
        _ => return None,
    };
    let [a, b] = args.as_slice() else { return None };
    (matches!(a.ty, Type::Int4Range | Type::Int4MultiRange) || a.ty == NUMERIC && symbol == "&&")
        .then_some((symbol, a, b))
}

// DDL and scans recognize the same typed tree, including the column identity.
pub(in crate::sql::engine) fn expression(expr: &Bound) -> Option<(usize, i32)> {
    let Kind::RangeCall(Op::Construct(Type::Int4Range), args) = &expr.kind else {
        return None;
    };
    let [lower, upper] = args.as_slice() else {
        return None;
    };
    let Kind::Column(column) = lower.kind else {
        return None;
    };
    let Kind::Binary(op, base, delta) = &upper.kind else {
        return None;
    };
    let Kind::Literal(Value::Integer(n)) = delta.kind else {
        return None;
    };
    if lower.ty != Type::Int4
        || upper.ty != Type::Int4
        || op != "+"
        || base.kind != lower.kind
        || delta.ty != Type::Int4
        || n < 0
    {
        return None;
    }
    Some((column, i32::try_from(n).ok()?))
}

pub(in crate::sql::engine) fn expression_value(value: &Value, offset: i32) -> Result<Int4Range> {
    let overflow = || SqlError::new("22003", "integer out of range");
    let lower = match value {
        Value::Integer(v) => Some(i32::try_from(*v).map_err(|_| overflow())?),
        // A NULL constructor argument denotes an unbounded endpoint.
        Value::Null => None,
        _ => return Err(limit("invalid SP-GiST expression input")),
    };
    let upper = lower
        .map(|n| n.checked_add(offset).ok_or_else(overflow))
        .transpose()?;
    int4range::canonical(lower, upper, true, false)
}

pub(in crate::sql::engine) fn key(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) | Kind::Parameter(_) => true,
        Kind::Cast(a, _) => key(a),
        Kind::RangeCall(Op::Construct(Type::Int4Range | NUMERIC), args)
        | Kind::MultiRange(Multi::Construct, args) => args.iter().all(key),
        _ => false,
    }
}

pub(in crate::sql::engine) struct Scan<'a> {
    index: &'a Definition,
    op: &'static str,
    key: &'a Bound,
    pub(in crate::sql::engine) covering: bool,
}

impl<'a> Scan<'a> {
    pub(in crate::sql::engine) fn resolve(
        table: &'a Table,
        term: &'a Bound,
        index_only: bool,
        query: &PreparedSelect<'_>,
    ) -> Option<Self> {
        let (op, a, b) = condition(term)?;
        let (column, offset) = match a.kind {
            Kind::Column(column) => (column, None),
            _ => {
                let (column, offset) = expression(a)?;
                (column, Some(offset))
            }
        };
        if !key(b) {
            return None;
        }
        let index = table
            .gist_indexes
            .iter()
            .flat_map(Definition::keys)
            .find(|i| i.column == column && i.range_offset == offset)?;
        Some(Self {
            index,
            op,
            key: b,
            covering: offset.is_none()
                && index_only
                && (index.partitioned && table.columns.len() == 1
                    || a.ty == NUMERIC
                        && query.order.is_empty()
                        && query.projections.iter().all(|p| covers(p, column))),
        })
    }

    pub(in crate::sql::engine) fn name(&self) -> &str {
        &self.index.name
    }

    pub(in crate::sql::engine) fn scan(
        &self,
        table: &Table,
        params: &[Value],
        context: EvaluationContext,
        bitmap: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let value = bind::evaluate(self.key, &[], params, context)?;
        if let Some(index) = self.index.numeric.get() {
            for (envelope, entries) in index.pages.iter().zip(index.entries.chunks(FANOUT)) {
                context.check_timeout()?;
                if Op::Overlap.evaluate(&[envelope.clone(), value.clone()], Type::Bool)?
                    != Value::Bool(true)
                {
                    continue;
                }
                for (range, pos) in entries {
                    context.check_timeout()?;
                    if Op::Overlap.evaluate(&[range.clone(), value.clone()], Type::Bool)?
                        != Value::Bool(true)
                    {
                        continue;
                    }
                    if self.covering {
                        let mut row = vec![Value::Null; table.columns.len()];
                        row[self.index.column] = range.clone();
                        if !emit(&row)? {
                            return Ok(());
                        }
                    } else if !emit(&table.rows[*pos])? {
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }
        let Some(query) = window(self.op, &value)? else {
            return Ok(());
        };
        let entries = if self.index.partitioned {
            let partition = self.index.partition(table)?;
            let entries = partition.range_entries(self.index.leaf_capacity(), query);
            if self.covering {
                // Canonical integer bounds, including infinities and empty, are lossless.
                for ([lo, hi], _) in entries {
                    let range = if lo > hi {
                        Int4Range::EMPTY
                    } else {
                        int4range::canonical(
                            lo.is_finite().then_some(lo as i32),
                            hi.is_finite().then_some(hi as i32),
                            true,
                            false,
                        )?
                    };
                    if !emit(&[Value::Int4Range(range)])? {
                        break;
                    }
                }
                return Ok(());
            }
            Some(entries)
        } else {
            None
        };
        let mut bits = if bitmap {
            vec![false; table.rows.len()]
        } else {
            Vec::new()
        };
        let mut visit = |slot: usize| {
            if bitmap {
                bits[slot] = true;
                Ok(true)
            } else {
                emit(&table.rows[slot])
            }
        };
        if let Some(entries) = entries {
            for (_, slot) in entries {
                if !visit(slot)? {
                    break;
                }
            }
        } else {
            let tree = self.index.tree(table)?;
            tree.walk(tree.levels.len() - 1, 0, &query, &mut visit)?;
        }
        for (slot, set) in bits.into_iter().enumerate() {
            if set && !emit(&table.rows[slot])? {
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn integer_range_indexes_prune_unrelated_intervals() {
    use crate::sql::run;
    for method in ["gist", "spgist"] {
        let mut catalog = Catalog::default();
        run("CREATE TABLE t (r int4range)", &mut catalog).unwrap();
        run(
            "INSERT INTO t SELECT int4range(i,i+2) FROM generate_series(1,1024) i",
            &mut catalog,
        )
        .unwrap();
        run(
            &format!("CREATE INDEX idx ON t USING {method}(r)"),
            &mut catalog,
        )
        .unwrap();
        let table = &catalog.tables["t"];
        let idx = &table.gist_indexes[0];
        let query = window("@>", &Value::Integer(50)).unwrap().unwrap();
        let mut hits = Vec::new();
        if idx.partitioned {
            hits = idx
                .partition(table)
                .unwrap()
                .range_entries(idx.leaf_capacity(), query)
                .into_iter()
                .map(|(_, slot)| slot)
                .collect();
        } else {
            let tree = idx.tree(table).unwrap();
            tree.walk(tree.levels.len() - 1, 0, &query, &mut |slot| {
                hits.push(slot);
                Ok(true)
            })
            .unwrap();
        }
        assert!(hits.contains(&48) && hits.contains(&49));
        assert!(hits.len() <= FANOUT);
        assert_eq!(
            run("SELECT count(*) FROM t WHERE r @> 50", &mut catalog)
                .unwrap()
                .rows,
            [vec![Value::Integer(2)]]
        );
    }
}

#[test]
fn expression_partition_prunes_offsets_and_preserves_unbounded_nulls() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE spans (x int, y int)", &mut catalog).unwrap();
    run(
        "INSERT INTO spans SELECT i, i FROM generate_series(1,512) i",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO spans VALUES (NULL, 500)", &mut catalog).unwrap();
    let bad = run(
        "CREATE INDEX wrong ON spans USING spgist(int4range(x, y + 7))",
        &mut catalog,
    );
    assert_eq!(bad.err().unwrap().code, "0A000");
    run(
        "CREATE INDEX spans_expr ON spans USING spgist(int4range(x, x + 7))",
        &mut catalog,
    )
    .unwrap();
    let table = &catalog.tables["spans"];
    let index = &table.gist_indexes[0];
    let query = window("@>", &Value::Integer(120)).unwrap().unwrap();
    let matches = index
        .partition(table)
        .unwrap()
        .range_entries(index.leaf_capacity(), query);
    let mut slots = matches
        .into_iter()
        .map(|(_, slot)| slot)
        .collect::<Vec<_>>();
    slots.sort_unstable();
    assert_eq!(slots, [113, 114, 115, 116, 117, 118, 119, 512]);
    assert_eq!(
        run(
            "SELECT count(*) FROM spans WHERE int4range(x, x + 6) @> 120",
            &mut catalog
        )
        .unwrap()
        .rows,
        [vec![Value::Integer(7)]]
    );
}
