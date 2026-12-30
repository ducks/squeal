use super::*;

pub(super) fn bind(
    names: Option<&[String]>,
    columns: &[Column],
    visible: &mut Vec<usize>,
    split: usize,
    context: BindingContext,
) -> Result<Bound> {
    let inferred;
    let names = if let Some(explicit) = names {
        explicit
    } else {
        let right: BTreeSet<_> = visible[split..].iter().map(|&i| &columns[i].name).collect();
        inferred = visible[..split]
            .iter()
            .map(|&i| &columns[i].name)
            .filter(|name| right.contains(name))
            .cloned()
            .collect::<Vec<_>>();
        if inferred.is_empty() {
            return Ok(Bound {
                kind: Kind::Literal(Value::Bool(true)),
                ty: Type::Bool,
                label: "?column?".into(),
            });
        }
        &inferred
    };
    if names.len() > 32 {
        return Err(limit("JOIN USING key limit exceeded"));
    }
    let mut keys = Vec::new();
    let mut used = BTreeSet::new();
    let mut predicate = None;
    for name in names {
        let find = |indices: &[usize], side: &str| -> Result<usize> {
            let mut matches = indices
                .iter()
                .copied()
                .filter(|i| columns[*i].name == *name);
            let index = matches.next().ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!(
                        "column \"{name}\" specified in USING clause does not exist in {side} table"
                    ),
                )
            })?;
            if matches.next().is_some() {
                return Err(SqlError::new(
                    "42702",
                    format!("common column name \"{name}\" appears more than once in {side} table"),
                ));
            }
            Ok(index)
        };
        let left = find(&visible[..split], "left")?;
        let right = find(&visible[split..], "right")?;
        if !used.insert(left) {
            return Err(SqlError::new(
                "42701",
                format!("column name \"{name}\" appears more than once in USING clause"),
            ));
        }
        used.insert(right);
        if columns[left].ty != columns[right].ty {
            return Err(SqlError::new(
                "0A000",
                "JOIN USING requires matching column types",
            ));
        }
        let field = |i: usize| Bound {
            kind: Kind::Column(i),
            ty: columns[i].ty,
            label: name.clone(),
        };
        let equal = bind::comparison("=", field(left), field(right), 1, context)?;
        predicate = Some(match predicate {
            None => equal,
            Some(previous) => Bound {
                kind: Kind::Binary("and".into(), Box::new(previous), Box::new(equal)),
                ty: Type::Bool,
                label: "?column?".into(),
            },
        });
        keys.push(left);
    }
    // Both sides stay available for qualified references, including unmatched right rows.
    keys.extend(visible.iter().copied().filter(|i| !used.contains(i)));
    *visible = keys;
    predicate.ok_or_else(|| SqlError::new("42601", "empty USING list"))
}

// Hash integer keys, retaining duplicate rows and never matching NULL keys.
pub(super) fn full(
    left: &SourcePlan<'_>,
    right: &SourcePlan<'_>,
    l: usize,
    r: usize,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let lhs = source_rows(left, 1, parameters, context)?;
    let rhs = source_rows(right, 1, parameters, context)?;
    let mut index = std::collections::HashMap::<i64, Vec<usize>>::new();
    for (slot, row) in rhs.iter().enumerate() {
        if let Value::Integer(value) = row[r] {
            index.entry(value).or_default().push(slot);
        }
    }
    let mut matches = vec![false; rhs.len()];
    let mut rows = Vec::new();
    let mut bytes = 0;
    let mut emit = |a: &[Value], b: &[Value]| {
        if rows.len() == MAX_ROWS {
            return Err(limit("full join row limit exceeded"));
        }
        let key = if a[l] == Value::Null { &b[r] } else { &a[l] };
        let result = a.iter().chain(b).chain(std::iter::once(key));
        bytes = write::budget(bytes, result.clone().map(Value::bytes).sum())?;
        rows.push(result.cloned().collect());
        Ok(())
    };
    let empty_left = vec![Value::Null; left.columns.len()];
    let empty_right = vec![Value::Null; right.columns.len()];
    for a in &lhs {
        context.check_timeout()?;
        if let Value::Integer(key) = a[l] {
            if let Some(hits) = index.get(&key) {
                for &i in hits {
                    matches[i] = true;
                    emit(a, &rhs[i])?;
                }
                continue;
            }
        }
        emit(a, &empty_right)?;
    }
    for (b, matched) in rhs.iter().zip(matches) {
        if !matched {
            emit(&empty_left, b)?;
        }
    }
    Ok(rows)
}
