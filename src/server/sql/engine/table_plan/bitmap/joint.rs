use super::*;

fn equality(expr: &Bound) -> Option<(usize, i64)> {
    let Kind::Binary(op, a, b) = &expr.kind else {
        return None;
    };
    let (Kind::Column(i), Kind::Literal(Value::Integer(n))) = (&a.kind, &b.kind) else {
        return None;
    };
    (op == "=" && a.ty == Type::Int4 && b.ty == Type::Int4).then_some((*i, *n))
}

impl<'a> Pair<'a> {
    pub(in super::super) fn joint(
        table: &'a Table,
        name: &str,
        catalog: &Catalog,
        predicate: &'a Bound,
        terms: &[&'a Bound],
    ) -> Option<Self> {
        if terms.len() != 3 || catalog.statistics.is_empty() {
            return None;
        }
        let oid = *catalog.relation_oids.get(name)?;
        let mut residual = Vec::new();
        let mut arms = None;
        for &term in terms {
            if let Kind::Binary(op, a, b) = &term.kind
                && op == "or"
            {
                arms = Some((a.as_ref(), b.as_ref()));
            } else {
                equality(term)?;
                residual.push(term);
            }
        }
        if residual.len() != 2 {
            return None;
        }
        let (a, b) = arms?;
        let probe = |expr: &'a Bound| {
            let (key, n) = equality(expr)?;
            indexes(table)
                .filter_map(|index| {
                    let Access::Ordinary(def) = index.access else {
                        return None;
                    };
                    let &[x, y] = def.columns.as_ref() else {
                        return None;
                    };
                    let (other, reverse) = if key == x {
                        (y, false)
                    } else if key == y {
                        (x, true)
                    } else {
                        return None;
                    };
                    let (&shared, m) = residual.iter().find_map(|term| {
                        let (slot, m) = equality(term)?;
                        (slot == other).then_some((term, m))
                    })?;
                    let (first, second, values) = if reverse {
                        (shared, expr, [m, n])
                    } else {
                        (expr, shared, [n, m])
                    };
                    let slots = [x, y].map(|i| table.physical_slot(i));
                    let cost = catalog
                        .statistics
                        .values()
                        .find_map(|s| s.estimate(oid, slots, values))?;
                    let leaf = Leaf {
                        second: Some((second, values)),
                        index,
                        alternatives: None,
                        predicate: first,
                        bounds: (
                            (Scalar::Integer(values[0]), false),
                            (Scalar::Integer(values[0]), true),
                        ),
                    };
                    let cond = Bound {
                        ty: Type::Bool,
                        label: String::new(),
                        kind: Kind::Binary(
                            "and".into(),
                            Box::new(first.clone()),
                            Box::new(second.clone()),
                        ),
                    };
                    Some((cost, leaf, cond))
                })
                .min_by_key(|p| p.0)
        };
        let (x, left, l) = probe(a)?;
        let (y, right, r) = probe(b)?;
        if left.index.name == right.index.name || x + y >= table.estimated_rows? {
            return None;
        }
        let recheck = Bound {
            ty: Type::Bool,
            label: String::new(),
            kind: Kind::Binary("or".into(), Box::new(l), Box::new(r)),
        };
        Some(Self {
            leaves: [left, right],
            predicate,
            union: true,
            recheck: Some(Box::new(recheck)),
            residual,
        })
    }
}
