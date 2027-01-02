//! Small cubes can be partitioned into cyclic prefix chains. Each
//! dimension subset appears once. A missing dimension sorts after SQL NULL.
use super::*;
use std::cmp::Ordering;

#[derive(PartialEq, Eq)]
enum Cell {
    Key(Value),
    Subtotal,
}
impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Key(a), Self::Key(b)) => crate::sql::order::compare(a, b),
            (Self::Key(_), _) => Ordering::Less,
            (_, Self::Key(_)) => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }
}
impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(super) fn scan(
    plan: &PreparedSelect<'_>,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    let targets = post_group(&plan.plans);
    let inputs = &plan.plans[..plan.plans.len() - usize::from(targets.is_some())];
    let columns = plan
        .group_by
        .iter()
        .map(|e| match e.kind {
            Kind::Column(slot) => slot,
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    let n = columns.len();
    let width = inputs.iter().map(|p| p.columns.len()).sum::<usize>();
    let mut bytes = charge(0, width * std::mem::size_of::<Value>())?;
    let mut groups = BTreeMap::new();
    groups.insert(
        (0, (0..n).map(|_| Cell::Subtotal).collect::<Vec<_>>()),
        (vec![Value::Null; width], aggregate::State::default()),
    );
    let mut seen = 0;
    view_execution::scan(
        inputs,
        plan.filter.as_ref(),
        parameters,
        context,
        &mut |row| {
            seen += 1;
            if seen > MAX_ROWS {
                return Err(limit("group input row limit exceeded"));
            }
            if let Some(filter) = &plan.filter {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            for first in 0..n {
                let sizes = if first == 0 { 0..=n } else { 1..=n - 1 };
                for size in sizes {
                    let dims = |i| columns[(first + i) % n];
                    let mut key = Vec::with_capacity(n);
                    let mut retained = bytes;
                    for i in 0..n {
                        key.push(if i < size {
                            let value = &row[dims(i)];
                            retained = charge(retained, value.bytes())?;
                            Cell::Key(value.clone())
                        } else {
                            Cell::Subtotal
                        });
                    }
                    let full = groups.len() == MAX_ROWS;
                    let (_, totals) = match groups.entry((first, key)) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            if full {
                                return Err(limit("cube group limit exceeded"));
                            }
                            for value in row {
                                retained = charge(retained, value.bytes())?;
                            }
                            bytes = retained;
                            let mut output = row.to_vec();
                            for i in size..n {
                                output[dims(i)] = Value::Null;
                            }
                            entry.insert((output, aggregate::State::default()))
                        }
                    };
                    let previous = totals.bytes();
                    totals.accumulate(&plan.aggregates, row, parameters, context)?;
                    bytes = charge(bytes - previous, totals.bytes())?;
                }
            }
            Ok(true)
        },
    )?;
    finish(plan, groups.into_values(), parameters, context, visit)
}
