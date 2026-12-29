use super::*;
use crate::sql::int4range::{self, Int4Range, multirange::Op as Multi};
use crate::sql::ranges::calls::Op;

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

pub(super) fn window(op: &str, key: &Value) -> Result<Option<Rect>> {
    let [lo, hi] = match key {
        Value::Null => return Ok(None),
        Value::Int4Range(r) => coordinates(*r),
        Value::Integer(n) => [*n as f64, *n as f64 + 1.0],
        Value::Text(s) => {
            let parts = int4range::multi(s)?;
            match (parts.first(), parts.last()) {
                (Some(first), Some(last)) => [coordinates(*first)[0], coordinates(*last)[1]],
                _ => [INF, NEG],
            }
        }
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
        Kind::Binary(op, a, b) if op == "=" && a.ty == Type::Int4Range => return Some(("=", a, b)),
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
    (a.ty == Type::Int4Range).then_some((symbol, a, b))
}

pub(in crate::sql::engine) fn key(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) | Kind::Parameter(_) => true,
        Kind::Cast(a, _) => key(a),
        Kind::RangeCall(Op::Construct(Type::Int4Range), args)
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
    ) -> Option<Self> {
        let (op, a, b) = condition(term)?;
        let Kind::Column(column) = a.kind else {
            return None;
        };
        if !key(b) {
            return None;
        }
        let index = table.gist_indexes.iter().find(|i| i.column == column)?;
        Some(Self {
            index,
            op,
            key: b,
            covering: index_only && index.partitioned && table.columns.len() == 1,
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
