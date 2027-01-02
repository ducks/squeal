use super::*;
use crate::sql::parser::{Expr, ExprKind, Select, Source};

const SLOT: &str = "\0subscript aggregate";

pub(super) struct Fold {
    query: Box<Select>,
    max: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Plan {
    Extreme { projection: Bound, max: bool },
    Collect(crate::sql::engine::series::Collect),
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "expected MIN or MAX over generate_subscripts or array_agg over generate_series",
    )
}

impl Fold {
    pub(super) fn parse(mut query: Select) -> Result<(Expr, Self)> {
        let series = matches!(query.sources.as_slice(), [Source::Series(..)]);
        if !series && !matches!(query.sources.as_slice(), [Source::Subscripts(..)]) {
            return Err(unsupported());
        }
        let Some(Item::Expr(mut expr, _)) = query.items.pop() else {
            return Err(unsupported());
        };
        let aggregate = match &mut expr.kind {
            ExprKind::Cast(inner, ..) if series => inner.as_mut(),
            ExprKind::MinMax(_, args) if !series => args
                .iter_mut()
                .find(|a| matches!(&a.kind,ExprKind::Call(n,_) if matches!(n.as_str(),"min"|"max")))
                .ok_or_else(unsupported)?,
            _ => &mut expr,
        };
        let ExprKind::Call(name, args) = &mut aggregate.kind else {
            return Err(unsupported());
        };
        if args.len() != 1
            || !(matches!(
                (series, name.as_str()),
                (false, "min" | "max") | (true, "array_agg")
            ))
        {
            return Err(unsupported());
        }
        let max = name == "max";
        query.items.push(Item::Expr(args.pop().unwrap(), None));
        aggregate.kind = ExprKind::Column(None, SLOT.into());
        Ok((
            expr,
            Self {
                query: Box::new(query),
                max,
            },
        ))
    }

    pub(super) fn bind(
        mut self,
        signature: &Signature,
        columns: &mut Vec<Column>,
        context: BindingContext,
    ) -> Result<Box<Plan>> {
        crate::sql::parameters::resolve(&mut self.query, &signature.types())?;
        if let ([Source::Series(alias, bounds)], [Item::Expr(value, _)]) =
            (self.query.sources.as_slice(), self.query.items.as_slice())
        {
            let (collect, ty) = crate::sql::engine::series::Collect::bind(
                alias.clone(),
                bounds.clone(),
                value,
                columns,
                context,
            )?;
            columns.push(Column {
                qualifier: None,
                name: SLOT.into(),
                ty,
            });
            return Ok(Box::new(Plan::Collect(collect)));
        }
        let projection = crate::sql::engine::subscripts::bind(
            &self.query,
            None,
            columns,
            &BTreeMap::new(),
            context,
        )?;
        let Type::Array(element) = projection.ty else {
            return Err(unsupported());
        };
        columns.push(Column {
            qualifier: None,
            name: SLOT.into(),
            ty: element.ty(),
        });
        Ok(Box::new(Plan::Extreme {
            projection,
            max: self.max,
        }))
    }
}

impl Plan {
    pub(super) fn evaluate(&self, args: &[Value], context: EvaluationContext) -> Result<Value> {
        let (projection, max) = match self {
            Self::Extreme { projection, max } => (projection, *max),
            Self::Collect(c) => return c.evaluate(args, context),
        };
        let Value::Array(array) = bind::evaluate(projection, args, args, context)? else {
            return Err(unsupported());
        };
        let values = array.values.into_iter().filter(|v| v != &Value::Null);
        Ok(if max { values.max() } else { values.min() }.unwrap_or(Value::Null))
    }
}
