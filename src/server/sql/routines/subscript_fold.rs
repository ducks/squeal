use super::*;
use crate::sql::parser::{Expr, ExprKind, Select, Source};

const SLOT: &str = "\0subscript aggregate";

pub(super) struct Fold {
    query: Box<Select>,
    max: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    projection: Bound,
    max: bool,
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "expected a single MIN or MAX over generate_subscripts",
    )
}

impl Fold {
    pub(super) fn parse(mut query: Select) -> Result<(Expr, Self)> {
        if !matches!(query.sources.as_slice(), [Source::Subscripts(..)]) {
            return Err(unsupported());
        }
        let Some(Item::Expr(mut expr, _)) = query.items.pop() else {
            return Err(unsupported());
        };
        let aggregate = match &mut expr.kind {
            ExprKind::MinMax(_, args) => args
                .iter_mut()
                .find(|a| matches!(&a.kind,ExprKind::Call(n,_) if matches!(n.as_str(),"min"|"max")))
                .ok_or_else(unsupported)?,
            _ => &mut expr,
        };
        let ExprKind::Call(name, args) = &mut aggregate.kind else {
            return Err(unsupported());
        };
        if !matches!(name.as_str(), "min" | "max") || args.len() != 1 {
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
        Ok(Box::new(Plan {
            projection,
            max: self.max,
        }))
    }
}

impl Plan {
    pub(super) fn evaluate(&self, args: &[Value], context: EvaluationContext) -> Result<Value> {
        let Value::Array(array) = bind::evaluate(&self.projection, args, args, context)? else {
            return Err(unsupported());
        };
        let values = array.values.into_iter().filter(|v| v != &Value::Null);
        Ok(if self.max { values.max() } else { values.min() }.unwrap_or(Value::Null))
    }
}
