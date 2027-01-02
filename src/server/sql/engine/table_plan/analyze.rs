use super::*;

impl Plan<'_> {
    pub(in crate::sql::engine) fn analyze_brin(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        let probe = self.brin.as_ref().ok_or_else(explain::unsupported)?;
        let [condition] = self.conditions.as_slice() else {
            return Err(explain::unsupported());
        };
        if !self.bitmap
            || !self.filters.is_empty()
            || !query.order.is_empty()
            || query.count.is_some()
            || query.offset.is_some()
            || self.count_rows
            || self.window
            || self.distinct_limit
            || query.distinct
            || query
                .projections
                .iter()
                .any(|expr| !matches!(expr.kind, Kind::Column(_)))
        {
            return Err(explain::unsupported());
        }
        let context = context.with_relations(&query.relations);
        let mut blocks = BTreeSet::new();
        let mut matches = 0usize;
        let mut rejected = 0usize;
        probe.scan_blocks(self.table, context, &mut |block, row| {
            blocks.insert(block);
            if bind::evaluate(condition, row, &[], context)? == Value::Bool(true) {
                matches += 1;
            } else {
                rejected += 1;
            }
            Ok(true)
        })?;
        let mut lines = Vec::new();
        let mut target = quote(self.name);
        if let Some(alias) = query.plans[0]
            .columns
            .first()
            .and_then(|c| c.qualifier.as_deref())
            .filter(|n| *n != self.name)
        {
            target.push(' ');
            target.push_str(&quote(alias));
        }
        explain::node(
            &mut lines,
            0,
            &format!("Bitmap Heap Scan on {target} (actual rows={matches}.00 loops=1)"),
        );
        explain::clauses_with_context(
            &mut lines,
            0,
            "Recheck Cond",
            &self.conditions,
            &query.plans,
            context,
        )?;
        if rejected > 0 {
            explain::detail(
                &mut lines,
                0,
                "Rows Removed by Index Recheck",
                &rejected.to_string(),
            );
        }
        if !blocks.is_empty() {
            explain::detail(
                &mut lines,
                0,
                "Heap Blocks",
                &format!("lossy={}", blocks.len()),
            );
        }
        // PostgreSQL 18.7 bringetbitmap reports ten tuples per lossy page.
        let tuples = blocks.len() * 10;
        explain::node(
            &mut lines,
            1,
            &format!(
                "Bitmap Index Scan on {} (actual rows={tuples}.00 loops=1)",
                quote(&probe.index.name)
            ),
        );
        explain::clauses_with_context(
            &mut lines,
            1,
            "Index Cond",
            &self.conditions,
            &query.plans,
            context,
        )?;
        explain::detail(&mut lines, 1, "Index Searches", "1");
        Ok(explain::output(lines))
    }
}
