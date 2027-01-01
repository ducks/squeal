use super::*;
use crate::sql::{
    enums::Registry,
    parser::{Expr, ExprKind},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Test {
    Null(bool),
    Compare(Comparison, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerCheck {
    field: Option<usize>,
    index: Option<i32>,
    test: Test,
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported container domain check")
}

fn integer(expr: &Expr) -> Result<i32> {
    match &expr.kind {
        ExprKind::Literal(Value::Integer(n), _) => i32::try_from(*n).map_err(|_| unsupported()),
        ExprKind::UnaryMinus(inner) => integer(inner)?.checked_neg().ok_or_else(unsupported),
        _ => Err(unsupported()),
    }
}

impl ContainerCheck {
    pub(super) fn compile(
        expr: &Expr,
        base: Type,
        registry: Option<&Registry>,
        out: &mut Vec<Self>,
    ) -> Result<()> {
        if out.len() >= 32 {
            return Err(SqlError::new("54000", "domain predicate limit exceeded"));
        }
        let (mut input, test) = match &expr.kind {
            ExprKind::Binary(op, l, r) if op == "and" => {
                Self::compile(l, base, registry, out)?;
                return Self::compile(r, base, registry, out);
            }
            ExprKind::Is(input, None, negate, true) => (input.as_ref(), Test::Null(*negate)),
            ExprKind::Binary(op, l, r) => {
                let operator = match op.as_str() {
                    "<" => Comparison::Less,
                    "<=" => Comparison::LessEqual,
                    ">" => Comparison::Greater,
                    ">=" => Comparison::GreaterEqual,
                    _ => return Err(unsupported()),
                };
                (l.as_ref(), Test::Compare(operator, integer(r)?))
            }
            _ => return Err(unsupported()),
        };
        let mut index = None;
        if let ExprKind::Binary(op, l, r) = &input.kind {
            if op != "[]" {
                return Err(unsupported());
            }
            index = Some(integer(r)?);
            input = l;
        }
        let mut field = None;
        if let ExprKind::Field(inner, name) = &input.kind {
            let Type::Composite(id) = base else {
                return Err(unsupported());
            };
            let fields = registry
                .and_then(|r| r.base.composites.get(&id))
                .ok_or_else(unsupported)?;
            field = Some(fields.iter().position(|f| &f.0 == name).ok_or_else(|| {
                SqlError::new("42703", format!("unknown composite field {name}"))
            })?);
            input = inner;
        }
        if !matches!(&input.kind,ExprKind::Column(None,name) if name=="value") {
            return Err(unsupported());
        }
        let check = Self { field, index, test };
        if !check.valid(base, registry) {
            return Err(unsupported());
        }
        out.push(check);
        Ok(())
    }

    pub(in crate::sql) fn valid(&self, base: Type, registry: Option<&Registry>) -> bool {
        let mut ty = match (base, self.field) {
            (Type::Composite(id), Some(i)) => {
                let Some((_, ty)) = registry
                    .and_then(|r| r.base.composites.get(&id))
                    .and_then(|fields| fields.get(i))
                else {
                    return false;
                };
                *ty
            }
            (Type::Int4 | Type::Array(crate::sql::array::Element::Int4), None) => base,
            _ => return false,
        };
        if self.index.is_some() {
            let Type::Array(element) = ty else {
                return false;
            };
            ty = element.ty();
        }
        matches!(self.test, Test::Null(_)) || matches!(ty, Type::Int2 | Type::Int4 | Type::Int8)
    }

    pub(super) fn accepts(self, mut value: &Value) -> bool {
        if let Some(i) = self.field {
            value = match value {
                Value::Null => &Value::Null,
                Value::Record(record) => record.field(i + 1).map_or(&Value::Null, |(_, v)| v),
                _ => return false,
            };
        }
        if let Some(index) = self.index {
            value = match value {
                Value::Null => &Value::Null,
                Value::Array(a) => match a.dimensions.as_slice() {
                    [d] => index
                        .checked_sub(d.lower)
                        .and_then(|n| usize::try_from(n).ok())
                        .and_then(|n| a.values.get(n))
                        .unwrap_or(&Value::Null),
                    _ => &Value::Null,
                },
                _ => return false,
            };
        }
        match self.test {
            Test::Null(negate) => matches!(value, Value::Null) != negate,
            Test::Compare(op, n) => match value {
                Value::Null => true,
                Value::Integer(x) => op.accepts(*x, i64::from(n)),
                _ => false,
            },
        }
    }
}
