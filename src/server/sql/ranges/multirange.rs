// Shared operations for typed and integer multiranges.
pub(super) mod operations;
pub(in crate::sql) mod storage;
pub(crate) const NUMERIC: Type = Type::MultiRange(MultiKind::Numeric);
use super::{calls::Op, *};
use crate::sql::int4range;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum MultiKind {
    Numeric,
    Timestamp,
    Timestamptz,
    Date,
    Int8,
    Text(u32),
    User(u32, Definition),
}

impl MultiKind {
    pub fn registered(self, registry: &crate::sql::enums::Registry) -> bool {
        !matches!(self, Self::Text(_) | Self::User(..))
            || registry.multirange(self.oid() as u32) == Some(self)
    }

    pub fn range(self) -> Kind {
        match self {
            Self::Numeric => Kind::Numeric,
            Self::Timestamp => Kind::Timestamp,
            Self::Timestamptz => Kind::Timestamptz,
            Self::Date => Kind::Date,
            Self::Int8 => Kind::Int8,
            Self::Text(id) => Kind::User(id, Definition::TextC),
            Self::User(id, def) => Kind::User(id, def),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Numeric => "nummultirange",
            Self::Timestamp => "tsmultirange",
            Self::Timestamptz => "tstzmultirange",
            Self::Date => "datemultirange",
            Self::Int8 => "int8multirange",
            Self::Text(_) | Self::User(..) => "multirange",
        }
    }

    pub fn oid(self) -> i32 {
        match self {
            Self::Numeric => 4532,
            Self::Timestamp => 4533,
            Self::Timestamptz => 4534,
            Self::Date => 4535,
            Self::Int8 => 4536,
            Self::Text(id) | Self::User(id, _) => id.saturating_add(1) as i32,
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Numeric,
        Self::Timestamp,
        Self::Timestamptz,
        Self::Date,
        Self::Int8,
    ];

    pub fn input(self, text: &str, context: EvaluationContext) -> Result<Value> {
        let kind = self.range();
        // Short exponent literals may expand substantially before overlapping
        // ranges can be merged. Bound that intermediate work separately.
        let mut remaining = 8 * 1024 * 1024usize;
        let parts = int4range::parse_parts(text, kind.text_limit(), |part| {
            let value = kind.input(part, context)?;
            if kind == Kind::Numeric {
                remaining = remaining.checked_sub(value.bytes()).ok_or_else(|| {
                    SqlError::new("54000", "numeric multirange expansion limit exceeded")
                })?;
            }
            Ok(value)
        })?;
        union(parts, Type::MultiRange(self))
    }
}

pub fn output(parts: &[Value], context: EvaluationContext) -> String {
    let mut text = String::from("{");
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            text.push(',');
        }
        text.push_str(
            &part
                .wire_with_context(context)
                .expect("non-null range component"),
        );
    }
    text.push('}');
    text
}

pub(in crate::sql) fn builtin(name: &str) -> Option<Type> {
    if name == "int4multirange" {
        return Some(Type::Int4MultiRange);
    }
    MultiKind::ALL
        .into_iter()
        .find(|kind| kind.name() == name)
        .map(Type::MultiRange)
}

pub fn union_type(input: Type, registry: Option<&crate::sql::enums::Registry>) -> Option<Type> {
    match input {
        Type::Int4Range | Type::Int4MultiRange => Some(Type::Int4MultiRange),
        Type::Range(kind @ Kind::User(oid, _)) => registry?
            .multirange(oid.checked_add(1)?)
            .filter(|k| k.range() == kind)
            .map(Type::MultiRange),
        Type::Range(kind) => MultiKind::ALL
            .into_iter()
            .find(|k| k.range() == kind)
            .map(Type::MultiRange),
        Type::MultiRange(_) => Some(input),
        _ => None,
    }
}

pub(in crate::sql) fn component_type(ty: Type) -> Type {
    match ty {
        Type::Int4MultiRange => Type::Int4Range,
        Type::MultiRange(kind) => Type::Range(kind.range()),
        _ => unreachable!("expected multirange type"),
    }
}

pub fn components(input: Value) -> Result<Vec<Value>> {
    match input {
        Value::Int4MultiRange(m) => Ok(m.parts().iter().copied().map(Value::Int4Range).collect()),
        Value::MultiRange(parts) => Ok(parts),
        Value::Range(_) | Value::Int4Range(_) => Ok(vec![input]),
        _ => Err(SqlError::new("XX000", "invalid multirange input")),
    }
}

fn finish(parts: Vec<Value>, output_type: Type) -> Result<Value> {
    if output_type == Type::Int4MultiRange {
        return int4range::multirange::Op::Construct.evaluate(&parts);
    }
    let Type::MultiRange(kind) = output_type else {
        unreachable!()
    };
    if output(&parts, Default::default()).len() > kind.range().text_limit() {
        return Err(SqlError::new("54000", "multirange output too long"));
    }
    Ok(Value::MultiRange(parts))
}

fn empty(value: &Value) -> bool {
    matches!(value, Value::Int4Range(int4range::Int4Range::EMPTY))
        || matches!(value, Value::Range(r) if r.bounds.is_none())
}

pub fn union(mut parts: Vec<Value>, output_type: Type) -> Result<Value> {
    if output_type == Type::Int4MultiRange {
        return finish(parts, output_type);
    }
    let ty = component_type(output_type);
    parts.retain(|part| !empty(part));
    parts.sort();
    let mut merged = Vec::new();
    for next in parts {
        if let Some(last) = merged.pop() {
            let pair = [last, next];
            if Op::Before.evaluate(&pair, Type::Bool)? == Value::Bool(true)
                && Op::Adjacent.evaluate(&pair, Type::Bool)? == Value::Bool(false)
            {
                merged.extend(pair);
            } else {
                merged.push(Op::Merge.evaluate(&pair, ty)?);
            }
        } else {
            merged.push(next);
        }
    }
    finish(merged, output_type)
}

pub fn intersect(left: Value, right: Value, ty: Type) -> Result<Value> {
    if !matches!(ty, Type::Int4MultiRange | Type::MultiRange(_)) {
        return Op::Intersect.evaluate(&[left, right], ty);
    }

    // Canonical inputs are sorted and have no touching components. The
    // component ending first cannot intersect any later opposite component.
    let a = components(left)?;
    let b = components(right)?;
    let mut parts = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let pair = [a[i].clone(), b[j].clone()];
        let overlap = Op::Intersect.evaluate(&pair, component_type(ty))?;
        if !empty(&overlap) {
            parts.push(overlap);
        }
        if Op::OverLeft.evaluate(&pair, Type::Bool)? == Value::Bool(true) {
            i += 1;
        } else {
            j += 1;
        }
    }
    finish(parts, ty)
}
