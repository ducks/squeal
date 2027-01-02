use crate::sql::{
    domains::Domain,
    enums::Registry,
    parser::{Expr, ExprKind},
    record,
    types::*,
};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RowDefault {
    Literal(String),
    Integers(Vec<i32>),
}

impl RowDefault {
    pub(in crate::sql) fn parse(expr: Expr, base: Type) -> Result<Self> {
        let unsupported = || SqlError::new("0A000", "unsupported composite domain default");
        let kind = match expr.kind {
            ExprKind::Cast(inner, ty, ..) if ty == base => inner.kind,
            value => value,
        };
        match kind {
            ExprKind::Literal(Value::Text(text), Type::Unknown) => Ok(Self::Literal(text)),
            ExprKind::Row(fields) => fields
                .into_iter()
                .map(|field| match field.kind {
                    ExprKind::Literal(Value::Integer(n), Type::Int4) => Ok(n as i32),
                    _ => Err(unsupported()),
                })
                .collect::<Result<_>>()
                .map(Self::Integers),
            _ => Err(unsupported()),
        }
    }
    pub(in crate::sql) fn bytes(&self) -> usize {
        match self {
            Self::Literal(text) => text.len(),
            Self::Integers(values) => std::mem::size_of_val(values.as_slice()),
        }
    }
    pub(in crate::sql) fn evaluate(&self, base: u32, registry: &Registry) -> Result<Value> {
        let context = EvaluationContext {
            enums: Some(registry),
            ..Default::default()
        };
        match self {
            Self::Literal(text) => record::input(text, base, context),
            Self::Integers(values) => {
                let fields = registry
                    .base
                    .composites
                    .get(&base)
                    .ok_or_else(|| SqlError::new("42704", "missing composite type"))?;
                if fields.len() != values.len() || fields.iter().any(|(_, ty)| *ty != Type::Int4) {
                    return Err(SqlError::new(
                        "0A000",
                        "integer row defaults require matching integer fields",
                    ));
                }
                record::build(
                    values
                        .iter()
                        .map(|n| Ok((Type::Int4, Value::Integer(i64::from(*n))))),
                    context,
                )
            }
        }
    }
    pub(in crate::sql) fn expression(&self, name: &str) -> String {
        let ty = crate::sql::regclass::quote(name);
        match self {
            Self::Literal(text) => format!("'{}'::{ty}", text.replace('\'', "''")),
            Self::Integers(values) => format!(
                "ROW({})::{ty}",
                values
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl Registry {
    pub(in crate::sql) fn row_default(&self, ty: Type) -> Option<&RowDefault> {
        let Type::Domain(Domain::UserComposite(id, _)) = ty else {
            return None;
        };
        self.definitions.get(&id)?.row_default.as_ref()
    }
    pub(in crate::sql) fn default_value(&self, ty: Type) -> Result<Value> {
        if let Type::Domain(domain @ Domain::UserComposite(_, base)) = ty
            && let Some(default) = self.row_default(ty)
        {
            let value = default.evaluate(base, self)?;
            domain.check_registered(&value, Some(self))?;
            Ok(value)
        } else {
            self.base.default_value(ty)
        }
    }
}
