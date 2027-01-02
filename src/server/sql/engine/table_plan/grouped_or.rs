use super::*;

struct Group<'a> {
    ty: Option<Type>,
    terms: Vec<&'a Bound>,
    values: Vec<&'a Bound>,
}

pub(super) struct Scan<'a> {
    index: &'a ordered_index::Definition,
    prefix: &'a Bound,
    value: i64,
    filter: &'a Bound,
    groups: Vec<Group<'a>>,
}

fn split<'a>(term: &'a Bound, column: usize, groups: &mut Vec<Group<'a>>) -> Option<()> {
    let (ty, value) = match &term.kind {
        Kind::Binary(op, a, b) if op == "or" => {
            split(a, column, groups)?;
            return split(b, column, groups);
        }
        Kind::Binary(op, a, b)
            if op == "="
                && matches!(a.kind,Kind::Column(i) if i==column)
                && matches!(b.ty, Type::Int2 | Type::Int4 | Type::Int8)
                && (matches!(b.kind, Kind::Literal(Value::Integer(_)))
                    || matches!(&b.kind,Kind::Cast(inner,_) if matches!(inner.kind,Kind::Literal(Value::Integer(_))))) =>
        {
            (Some(b.ty), Some(b.as_ref()))
        }
        Kind::Is(arg, None, false) if matches!(arg.kind,Kind::Column(i) if i==column) => {
            (None, None)
        }
        _ => return None,
    };
    let pos = groups.iter().position(|g| g.ty == ty).unwrap_or_else(|| {
        groups.push(Group {
            ty,
            terms: vec![],
            values: vec![],
        });
        groups.len() - 1
    });
    groups[pos].terms.push(term);
    groups[pos].values.extend(value);
    Some(())
}
impl Group<'_> {
    fn targets(&self, context: EvaluationContext) -> Result<Vec<i64>> {
        self.values
            .iter()
            .map(|term| match bind::evaluate(term, &[], &[], context)? {
                Value::Integer(n) => Ok(n),
                _ => Err(limit("invalid integer array constant")),
            })
            .collect()
    }
}
impl<'a> Scan<'a> {
    pub(super) fn build(table: &'a Table, terms: &[&'a Bound]) -> Option<Self> {
        let &[prefix, filter] = terms else {
            return None;
        };
        let Kind::Binary(op, a, b) = &prefix.kind else {
            return None;
        };
        let (Kind::Column(first), Kind::Literal(Value::Integer(value))) = (&a.kind, &b.kind) else {
            return None;
        };
        if op != "=" || a.ty != Type::Int4 || b.ty != Type::Int4 {
            return None;
        }
        table.ordered_indexes.iter().find_map(|index| {
            if index.expressions.is_some()
                || index.predicate.is_some()
                || index.order.is_some()
                || index.columns[0] != *first
            {
                return None;
            }
            let second = *index.columns.get(1)?;
            if table.columns[second].ty != Type::Int4 {
                return None;
            }
            let mut groups = vec![];
            split(filter, second, &mut groups)?;
            (groups.len() > 1).then_some(Self {
                index,
                prefix,
                value: *value,
                filter,
                groups,
            })
        })
    }
    pub(super) fn scan(
        &self,
        table: &Table,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let rows = &table.rows;
        let entries = &self.index.positions;
        let first = self.index.columns[0];
        let second = self.index.columns[1];
        let lo =
            entries.partition_point(|&i| scalar(&rows[i][first]) < Scalar::Integer(self.value));
        let hi =
            entries.partition_point(|&i| scalar(&rows[i][first]) <= Scalar::Integer(self.value));
        let entries = &entries[lo..hi];
        let mut bits = vec![0u64; rows.len().div_ceil(64)];
        for group in &self.groups {
            let mut targets = group
                .targets(context)?
                .into_iter()
                .map(Scalar::Integer)
                .collect::<Vec<_>>();
            if group.ty.is_none() {
                targets.push(Scalar::Null)
            }
            for n in targets {
                let start = entries.partition_point(|&i| scalar(&rows[i][second]) < n);
                for &i in &entries[start..] {
                    if scalar(&rows[i][second]) != n {
                        break;
                    }
                    context.check_timeout()?;
                    bits[i / 64] |= 1 << (i % 64);
                }
            }
        }
        for (block, mut word) in bits.into_iter().enumerate() {
            while word != 0 {
                let row = &rows[64 * block + word.trailing_zeros() as usize];
                word &= word - 1;
                if bind::evaluate(self.filter, row, parameters, context)? == Value::Bool(true)
                    && !visit(row)?
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        let render = |expr| explain::typed_expression(expr, &query.plans, false, context);
        let prefix = render(self.prefix)?;
        let key = quote(&query.plans[0].columns[self.index.columns[1]].name);
        let mut rechecks = vec![];
        let mut probes = vec![];
        for group in &self.groups {
            let terms = group
                .terms
                .iter()
                .map(|&term| render(term))
                .collect::<Result<Vec<_>>>()?;
            let clause = if terms.len() == 1 {
                terms[0].clone()
            } else {
                format!("({})", terms.join(" OR "))
            };
            rechecks.push(format!("({prefix} AND {clause})"));
            let condition = if let Some(ty) = group.ty
                && group.values.len() > 1
            {
                let values = group
                    .targets(context)?
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                format!("({key} = ANY ('{{{values}}}'::{}[]))", ty.display_name())
            } else {
                terms[0].clone()
            };
            probes.push(format!("({prefix} AND {condition})"));
        }
        explain::node(lines, depth, &format!("Bitmap Heap Scan on {target}"));
        explain::detail(
            lines,
            depth,
            "Recheck Cond",
            &format!("({})", rechecks.join(" OR ")),
        );
        explain::detail(lines, depth, "Filter", &render(self.filter)?);
        explain::node(lines, depth + 1, "BitmapOr");
        for condition in probes {
            explain::node(
                lines,
                depth + 2,
                &format!("Bitmap Index Scan on {}", quote(&self.index.name)),
            );
            explain::detail(lines, depth + 2, "Index Cond", &condition);
        }
        Ok(())
    }
}
