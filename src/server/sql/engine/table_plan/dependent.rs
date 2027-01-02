use super::*;
use crate::sql::discovery::Kind::{Circle, Polygon};
use crate::sql::functions::Function;

pub(super) struct Target<'a> {
    index: &'a gist::Definition,
    point: &'a Bound,
    secondary: Option<&'a Bound>,
}

impl<'a> Target<'a> {
    pub(super) fn build(table: &'a Table, query: &'a PreparedSelect<'_>) -> Option<Self> {
        if query.outer_parameters.is_empty()
            || query.filter.is_some()
            || query.window.is_some()
            || query.distinct
        {
            return None;
        }
        if let [
            (Key::Expression(first), false),
            (Key::Expression(second), false),
        ] = query.order.as_slice()
        {
            let point_arg = |expr: &'a Bound| {
                let Kind::Binary(op, left, right) = &expr.kind else {
                    return None;
                };
                let Kind::Column(slot) = left.kind else {
                    return None;
                };
                (op == "<->"
                    && left.ty == crate::sql::geometry::spatial::POINT
                    && right.ty == left.ty
                    && matches!(right.kind, Kind::Parameter(_) | Kind::Literal(_)))
                .then_some((slot, right.as_ref()))
            };
            let (slot, point) = point_arg(first)?;
            let (other, secondary) = point_arg(second)?;
            let index = table
                .gist_indexes
                .iter()
                .find(|idx| idx.partitioned && idx.column == slot && slot == other)?;
            return Some(Self {
                index,
                point,
                secondary: Some(secondary),
            });
        }
        let [(Key::Expression(order), false)] = query.order.as_slice() else {
            return None;
        };
        let Kind::Binary(op, key, point) = &order.kind else {
            return None;
        };
        let Kind::Column(slot) = key.kind else {
            return None;
        };
        if op != "<->"
            || !matches!(key.ty, Type::Scalar(Circle | Polygon))
            || !matches!(point.kind, Kind::Geometry(Function::Point, _, _))
            || !spatial_key(point)
        {
            return None;
        }
        let index = table
            .gist_indexes
            .iter()
            .find(|idx| idx.column == slot && !idx.partitioned)?;
        Some(Self {
            index,
            point,
            secondary: None,
        })
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        parameters: &[Value],
        context: EvaluationContext,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let target = bind::evaluate(self.point, &[], parameters, context)?;
        if let Some(secondary) = self.secondary {
            let tie = bind::evaluate(secondary, &[], parameters, context)?;
            return self
                .index
                .distance_pair(table, [target, tie], context, emit);
        }
        if target == Value::Null {
            // All distances compare equal when the target is null.
            for row in table.rows.iter() {
                if !emit(row)? {
                    break;
                }
            }
            return Ok(());
        }
        self.index.scan_distance(table, &target, emit)
    }
}

// The outer series and scalar subplan have separate scopes. Name each
// parameter from the outer column it captures, retaining explicit casts.
pub(in crate::sql::engine) fn explain_series(
    query: &PreparedSelect<'_>,
    scans: crate::sql::settings::ScanSettings,
) -> Option<Output> {
    let [inner] = query.memberships.as_slice() else {
        return None;
    };
    let [series] = query.plans.as_slice() else {
        return None;
    };
    if !matches!(series.kind, SourceKind::Series(_))
        || query.distinct
        || query.window.is_some()
        || !query.aggregates.is_empty()
        || query.filter.is_some()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || !query.order.is_empty()
        || query.offset.is_some()
        || query.count.is_some()
        || query.union.is_some()
        || !query
            .projections
            .iter()
            .any(|p| matches!(p.kind, Kind::ScalarSelect(0)))
        || inner.offset.is_some()
        || inner.count.is_none()
    {
        return None;
    }
    let scan = Plan::build(inner, scans)?;
    let target = scan.dependent.as_ref()?;
    let Kind::Geometry(Function::Point, x, y) = &target.point.kind else {
        return None;
    };
    let alias = quote(series.columns.first()?.qualifier.as_deref()?);
    let coordinate = |bound: &Bound| -> Option<String> {
        let Kind::Cast(arg, _) = &bound.kind else {
            return None;
        };
        let Kind::Parameter(i) = arg.kind else {
            return None;
        };
        let offset = i.checked_sub(query.parameter_types.len())?;
        let &(column, _) = inner.outer_parameters.get(offset)?;
        let name = quote(&series.columns.get(column)?.name);
        Some(format!("({alias}.{name})::{}", bound.ty.display_name()))
    };
    let key = quote(&scan.table.columns[target.index.column].name);
    let order = format!("({key} <-> point({}, {}))", coordinate(x)?, coordinate(y)?);
    let name = quote(&target.index.name);
    let table = quote(scan.name);
    let mut lines = vec![
        format!("Function Scan on generate_series {alias}"),
        "  SubPlan 1".into(),
    ];
    let mut nodes = vec![];
    explain::node(&mut nodes, 1, "Limit");
    explain::node(
        &mut nodes,
        2,
        &format!("Index Scan using {name} on {table}"),
    );
    explain::detail(&mut nodes, 2, "Order By", &order);
    lines.extend(nodes.into_iter().map(|line| format!("  {line}")));
    Some(explain::output(lines))
}
