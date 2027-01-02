use super::*;

pub(in crate::sql::engine::table_plan) struct Tree<'a> {
    original: &'a Bound,
    node: Node<'a>,
}
enum Node<'a> {
    Leaf(&'a ordered_index::Definition, Vec<Qual<'a>>),
    Pair(bool, Box<Tree<'a>>, Box<Tree<'a>>),
}
struct Qual<'a> {
    term: &'a Bound,
    slot: usize,
    list: Option<Alternatives>,
}

impl<'a> Qual<'a> {
    fn bind(term: &'a Bound, key: &ordered_index::Definition) -> Option<Self> {
        key.columns.iter().enumerate().find_map(|(slot,&column)|{
            let list=Alternatives::resolve(term,column);
            if list.is_none() && !matches!(&term.kind,Kind::Binary(op,a,b) if matches!(op.as_str(),"="|">"|"<"|">="|"<=")&&matches!(a.kind,Kind::Column(i) if i==column)&&matches!(b.kind,Kind::Literal(Value::Integer(_)))&&a.ty==Type::Int4&&b.ty==Type::Int4){return None}
            Some(Self{term,slot,list})
        })
    }
    fn explain(
        &self,
        query: &PreparedSelect<'_>,
        key: &ordered_index::Definition,
    ) -> Result<String> {
        let Some(list) = &self.list else {
            return explain::expression(self.term, &query.plans, false);
        };
        let name = quote(&query.plans[0].columns[key.columns[self.slot]].name);
        let values = list
            .values
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!(
            "({name} {} ANY ('{{{values}}}'::integer[]))",
            list.op
        ))
    }
}

impl<'a> Tree<'a> {
    pub(in crate::sql::engine::table_plan) fn build(
        table: &'a Table,
        expr: &'a Bound,
        work_kb: usize,
    ) -> Option<Self> {
        if table.rows.len().div_ceil(64) * 8 * 9 > work_kb * 1024 {
            return None;
        }
        let tree = Self::branch(table, expr, 0)?;
        (tree.has_union() && tree.has_array()).then_some(tree)
    }
    fn branch(table: &'a Table, expr: &'a Bound, depth: usize) -> Option<Self> {
        if depth > 8 {
            return None;
        }
        let mut terms = Vec::new();
        clauses(expr, &mut terms);
        let candidate = table
            .ordered_indexes
            .iter()
            .filter(|idx| {
                idx.order.is_none() && idx.predicate.is_none() && idx.expressions.is_none()
            })
            .filter_map(|idx| {
                let mut quals = terms
                    .iter()
                    .map(|term| Qual::bind(term, idx))
                    .collect::<Option<Vec<_>>>()?;
                quals.sort_by_key(|q| q.slot);
                Some((idx, quals))
            })
            .min_by_key(|(_, quals)| quals[0].slot);
        let node = if let Some((idx, quals)) = candidate {
            Node::Leaf(idx, quals)
        } else {
            let Kind::Binary(op, l, r) = &expr.kind else {
                return None;
            };
            if !matches!(op.as_str(), "or" | "and") {
                return None;
            }
            Node::Pair(
                op == "or",
                Box::new(Self::branch(table, l, depth + 1)?),
                Box::new(Self::branch(table, r, depth + 1)?),
            )
        };
        Some(Self {
            original: expr,
            node,
        })
    }
    fn has_union(&self) -> bool {
        matches!(&self.node,Node::Pair(or,l,r) if *or||l.has_union()||r.has_union())
    }
    fn has_array(&self) -> bool {
        match &self.node {
            Node::Leaf(_, terms) => terms.iter().any(|t| t.list.is_some()),
            Node::Pair(_, l, r) => l.has_array() || r.has_array(),
        }
    }
    fn mask(&self, table: &Table, context: EvaluationContext) -> Result<Vec<u64>> {
        match &self.node {
            Node::Pair(or, l, r) => {
                let mut bits = l.mask(table, context)?;
                for (a, b) in bits.iter_mut().zip(r.mask(table, context)?) {
                    if *or { *a |= b } else { *a &= b }
                }
                Ok(bits)
            }
            Node::Leaf(index, terms) => {
                let mut bits = vec![0; table.rows.len().div_ceil(64)];
                'row: for &i in &index.positions {
                    context.check_timeout()?;
                    for term in terms {
                        if bind::evaluate(term.term, &table.rows[i], &[], context)?
                            != Value::Bool(true)
                        {
                            continue 'row;
                        }
                    }
                    bits[i / 64] |= 1u64 << (i % 64);
                }
                Ok(bits)
            }
        }
    }
    pub(in crate::sql::engine::table_plan) fn scan(
        &self,
        table: &Table,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        for (block, mut bits) in self.mask(table, context)?.into_iter().enumerate() {
            while bits != 0 {
                let row = &table.rows[64 * block + bits.trailing_zeros() as usize];
                bits &= bits - 1;
                if bind::evaluate(self.original, row, &[], context)? == Value::Bool(true)
                    && !visit(row)?
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
    fn residual(&self) -> Option<&Bound> {
        let Node::Pair(or, l, r) = &self.node else {
            return None;
        };
        if *or {
            return (l.residual().is_some()
                || r.residual().is_some()
                || [l, r].iter().any(
                    |branch| matches!(&branch.original.kind,Kind::Binary(op,..) if op=="or"),
                ))
            .then_some(self.original);
        }
        match (l.residual(), r.residual()) {
            (Some(_), Some(_)) => Some(self.original),
            (a, b) => a.or(b),
        }
    }
    fn recheck(&self, query: &PreparedSelect<'_>) -> Result<String> {
        match &self.node {
            Node::Pair(or, l, r) => Ok(format!(
                "({} {} {})",
                l.recheck(query)?,
                if *or { "OR" } else { "AND" },
                r.recheck(query)?
            )),
            Node::Leaf(..) => explain::expression(self.original, &query.plans, false),
        }
    }
    pub(in crate::sql::engine::table_plan) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        explain::node(lines, depth, &format!("Bitmap Heap Scan on {target}"));
        explain::detail(lines, depth, "Recheck Cond", &self.recheck(query)?);
        if let Some(filter) = self.residual() {
            explain::detail(
                lines,
                depth,
                "Filter",
                &explain::expression(filter, &query.plans, false)?,
            )
        }
        self.describe(query, lines, depth + 1)
    }
    fn describe(
        &self,
        query: &PreparedSelect<'_>,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        match &self.node {
            Node::Pair(or, l, r) => {
                explain::node(lines, depth, if *or { "BitmapOr" } else { "BitmapAnd" });
                l.describe(query, lines, depth + 1)?;
                r.describe(query, lines, depth + 1)?;
            }
            Node::Leaf(idx, terms) => {
                explain::node(
                    lines,
                    depth,
                    &format!("Bitmap Index Scan on {}", quote(&idx.name)),
                );
                let mut clauses = terms
                    .iter()
                    .map(|t| t.explain(query, idx))
                    .collect::<Result<Vec<_>>>()?;
                let condition = if clauses.len() == 1 {
                    clauses.pop().unwrap()
                } else {
                    format!("({})", clauses.join(" AND "))
                };
                explain::detail(lines, depth, "Index Cond", &condition);
            }
        }
        Ok(())
    }
}
