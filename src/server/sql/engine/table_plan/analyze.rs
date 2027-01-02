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

impl Plan<'_> {
    pub(in crate::sql::engine) fn analyze_json(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        let Some(Index {
            name,
            access: Access::Gin(gin),
            ..
        }) = &self.index
        else {
            return Err(explain::unsupported());
        };
        if !self.bitmap
            || gin.class.is_some()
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
                .any(|p| !matches!(p.kind, Kind::Column(_)))
        {
            return Err(explain::unsupported());
        }
        let context = context.with_relations(&query.relations);
        let mut bits = vec![0u64; self.table.rows.len().div_ceil(64)];
        gin.array_positions(&self.conditions, context, &mut bits)?;
        let mut hits = 0usize;
        let mut rejected = 0usize;
        let mut filtered = 0usize;
        for (block, mut word) in bits.into_iter().enumerate() {
            'rows: while word != 0 {
                let pos = block * 64 + word.trailing_zeros() as usize;
                word &= word - 1;
                context.check_timeout()?;
                hits += 1;
                let row = &self.table.rows[pos];
                for condition in &self.conditions {
                    if bind::evaluate(condition, row, &[], context)? != Value::Bool(true) {
                        rejected += 1;
                        continue 'rows;
                    }
                }
                for filter in &self.filters {
                    if bind::evaluate(filter, row, &[], context)? != Value::Bool(true) {
                        filtered += 1;
                        continue 'rows;
                    }
                }
            }
        }
        let rows = hits - rejected - filtered;
        let relation = serde_json::json!(self.name);
        let index = serde_json::json!(name);
        let alias = serde_json::json!(
            query.plans[0]
                .columns
                .first()
                .and_then(|c| c.qualifier.as_deref())
                .unwrap_or(self.name)
        );
        // Keep two decimal places for EXPLAIN's per-loop average. JSON
        // extraction preserves the source spelling of numeric values.
        let filter = if self.filters.is_empty() {
            String::new()
        } else {
            format!(r#""Rows Removed by Filter": {filtered},"#)
        };
        let json = format!(
            r#"[{{"Plan":{{"Node Type":"Bitmap Heap Scan","Relation Name":{relation},"Alias":{alias},"Actual Rows":{rows}.00,"Actual Loops":1,"Rows Removed by Index Recheck":{rejected},{filter}"Plans":[{{"Node Type":"Bitmap Index Scan","Parent Relationship":"Outer","Index Name":{index},"Actual Rows":{hits}.00,"Actual Loops":1}}]}}}}]"#
        );
        Ok(Output {
            is_query: true,
            columns: vec![Column {
                qualifier: None,
                name: "QUERY PLAN".into(),
                ty: Type::Json,
            }],
            rows: vec![vec![Value::Json(json)]],
            relations: Default::default(),
            tag: "EXPLAIN".into(),
        })
    }
}
