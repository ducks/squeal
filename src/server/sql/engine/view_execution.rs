use super::*;

type Visitor<'a> = dyn FnMut(&[Value]) -> Result<bool> + 'a;

pub(super) fn scan(
    plans: &[SourcePlan<'_>],
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut Visitor<'_>,
) -> Result<()> {
    if let [
        SourcePlan {
            kind: SourceKind::View(inner),
            ..
        },
    ] = plans
    {
        // Stored view definitions cannot contain parameters from the outer statement.
        return inner.visit_rows(context, visit);
    }
    match scan_rows(plans, parameters, context)? {
        Cow::Borrowed(rows) => {
            for row in rows {
                if !visit(row)? {
                    break;
                }
            }
        }
        Cow::Owned(rows) => {
            for row in rows {
                if !visit(&row)? {
                    break;
                }
            }
        }
    }
    Ok(())
}

impl PreparedSelect<'_> {
    fn visit_rows(&self, context: EvaluationContext, visit: &mut Visitor<'_>) -> Result<()> {
        if self.distinct || !self.order.is_empty() {
            // Sorting and DISTINCT consume their input before producing rows.
            for row in self.execute_with_context(&[], context)?.rows {
                if !visit(&row)? {
                    break;
                }
            }
            return Ok(());
        }
        let context = context.with_relations(&self.relations);
        let offset = page_count(self.offset.as_ref(), "OFFSET", &[], context)?.unwrap_or(0);
        let count = page_count(self.count.as_ref(), "LIMIT", &[], context)?;
        if count == Some(0) {
            return Ok(());
        }
        let mut seen = 0u64;
        let mut bytes = self.relations.bytes();
        if bytes > MAX_BYTES {
            return Err(limit("query relation-name memory limit exceeded"));
        }
        scan(&self.plans, &[], context, &mut |row| {
            if let Some(filter) = &self.filter {
                if bind::evaluate(filter, row, &[], context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            let mut projected = Vec::with_capacity(self.projections.len());
            for expression in &self.projections {
                let value = bind::evaluate(expression, row, &[], context)?;
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|bytes| *bytes <= MAX_BYTES)
                    .ok_or_else(|| limit("query result memory limit exceeded"))?;
                projected.push(value);
            }
            seen += 1;
            if seen > offset && !visit(&projected)? {
                return Ok(false);
            }
            Ok(count.is_none_or(|count| seen < offset.saturating_add(count)))
        })
    }
}
