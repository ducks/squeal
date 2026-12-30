use super::*;
use crate::sql::bind::{self, Bound};
use crate::sql::int4range;
use std::borrow::Cow;

pub fn subtype(ty: Type) -> Option<Type> {
    match ty.domain_base() {
        Type::Range(kind) => Some(kind.subtype()),
        Type::Int4Range => Some(Type::Int4),
        _ => None,
    }
}

// Keep the compact int4range representation in storage and on the wire.
// Its finite endpoints are always canonical [lower, upper).
fn bounds(value: &Value) -> Result<Option<Cow<'_, Bounds>>> {
    match value {
        Value::Range(r) => Ok(r.bounds.as_ref().map(Cow::Borrowed)),
        Value::Int4Range(r) => Ok(r.endpoints().map(|(lo, hi)| {
            Cow::Owned(Bounds {
                lower: lo.map(|i| (Value::Integer(i.into()), Reverse(true))),
                upper: hi.map_or(Upper::Infinite, |i| {
                    Upper::Finite(Value::Integer(i.into()), false)
                }),
            })
        })),
        _ => Err(SqlError::new("XX000", "invalid range argument")),
    }
}

fn construct(ty: Type, lo: Option<Value>, hi: Option<Value>, li: bool, ui: bool) -> Result<Value> {
    match ty {
        Type::Int4Range => {
            let int = |v| match v {
                Value::Integer(i) => {
                    i32::try_from(i).map_err(|_| SqlError::new("22003", "integer out of range"))
                }
                _ => Err(SqlError::new("XX000", "invalid integer range bound")),
            };
            Ok(Value::Int4Range(int4range::canonical(
                lo.map(int).transpose()?,
                hi.map(int).transpose()?,
                li,
                ui,
            )?))
        }
        Type::Range(kind) => Ok(Value::Range(Box::new(kind.canonical(lo, hi, li, ui)?))),
        _ => Err(SqlError::new("XX000", "invalid range type")),
    }
}

fn element_type(ty: Type) -> Type {
    if matches!(ty, Type::Collated(_)) {
        Type::Text
    } else {
        ty.base_type()
    }
}

fn implicit(from: Type, target: Type) -> bool {
    from == Type::Unknown
        || from.base_type() == target
        || (from == Type::Int4 && target.domain_base() == Type::Int4)
        || matches!(
            (from, target),
            (Type::Int2, Type::Int4 | Type::Int8)
                | (Type::Int4, Type::Int8)
                | (
                    Type::Int2 | Type::Int4 | Type::Int8,
                    Type::Numeric | Type::Float8
                )
                | (
                    Type::Float4 | Type::Numeric | Type::NumericModified { .. },
                    Type::Float8
                )
                | (Type::Bit(_), Type::Varbit(_))
                | (Type::Varchar(_), Type::Text)
                | (Type::Date, Type::Timestamp(_) | Type::Timestamptz(_))
                | (Type::Timestamp(_), Type::Timestamptz(_))
        )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Construct(Type),
    Lower,
    Upper,
    LowerInc,
    UpperInc,
    LowerInf,
    UpperInf,
    Empty,
    ContainsElement,
    ElementContained,
    Contains,
    Contained,
    Adjacent,
    Overlap,
    Before,
    After,
    OverLeft,
    OverRight,
    Union,
    Merge,
    Intersect,
    Minus,
}

impl Op {
    pub fn named(name: &str) -> Option<Self> {
        if let Some(op) = multirange::operations::named(name) {
            return Some(op);
        }
        Some(match name {
            "int4range" => Self::Construct(Type::Int4Range),
            "lower_inc" => Self::LowerInc,
            "lower_inf" => Self::LowerInf,
            "upper_inc" => Self::UpperInc,
            "upper_inf" => Self::UpperInf,
            "isempty" => Self::Empty,
            "range_contains_elem" => Self::ContainsElement,
            "elem_contained_by_range" => Self::ElementContained,
            "range_contains" => Self::Contains,
            "range_contained_by" => Self::Contained,
            "range_adjacent" => Self::Adjacent,
            "range_overlaps" => Self::Overlap,
            "range_before" => Self::Before,
            "range_after" => Self::After,
            "range_overleft" => Self::OverLeft,
            "range_overright" => Self::OverRight,
            "range_union" => Self::Union,
            "range_merge" => Self::Merge,
            "range_intersect" => Self::Intersect,
            "range_minus" => Self::Minus,
            _ => {
                if let Some(ty) =
                    multirange::builtin(name.strip_prefix("\0variadic.").unwrap_or(name))
                {
                    Self::Construct(ty)
                } else {
                    Self::Construct(Type::Range(KINDS.into_iter().find(|k| k.name() == name)?))
                }
            }
        })
    }

    pub fn resolve(name: &str, schema: Option<&str>, context: BindingContext) -> Option<Self> {
        if let Some(op) =
            Self::named(name).filter(|_| schema.is_none() || schema == Some("pg_catalog"))
        {
            return Some(op);
        }
        if !context.search_path.public_visible(schema) {
            return None;
        }
        let registry = context.enums?;
        // Leave same-name routine overloads to the ordinary function resolver.
        if context
            .routines
            .is_some_and(|r| r.named("public", name).next().is_some())
        {
            return None;
        }
        if let Some(kind) = registry.multirange_constructor(name) {
            return Some(Self::Construct(Type::MultiRange(kind)));
        }
        let kind = registry.range(registry.resolve(schema, name)?)?;
        Some(Self::Construct(Type::Range(kind)))
    }

    pub fn operator(symbol: &str) -> Option<Self> {
        Some(match symbol {
            "@>" => Self::Contains,
            "<@" => Self::Contained,
            "-|-" => Self::Adjacent,
            "&&" => Self::Overlap,
            "<<" => Self::Before,
            ">>" => Self::After,
            "&<" => Self::OverLeft,
            "&>" => Self::OverRight,
            "+" => Self::Union,
            "*" => Self::Intersect,
            "-" => Self::Minus,
            _ => return None,
        })
    }

    pub fn bind_operator(
        self,
        mut left: Bound,
        mut right: Bound,
        context: BindingContext,
    ) -> Result<Bound> {
        if matches!(left.ty, Type::MultiRange(_)) || matches!(right.ty, Type::MultiRange(_)) {
            return multirange::operations::bind(self, None, vec![left, right], context);
        }
        if left.ty.domain_base() == Type::Int4Range {
            left = bind::coerce_with_context(left, Type::Int4Range, context)?;
        }
        if right.ty.domain_base() == Type::Int4Range {
            right = bind::coerce_with_context(right, Type::Int4Range, context)?;
        }
        if left.ty == Type::Unknown && subtype(right.ty).is_some() {
            left = bind::coerce_with_context(left, right.ty, context)?;
        }
        if right.ty == Type::Unknown && subtype(left.ty).is_some() {
            right = bind::coerce_with_context(right, left.ty, context)?;
        }
        let op = match self {
            Self::Contains if subtype(left.ty) == Some(element_type(right.ty)) => {
                Self::ContainsElement
            }
            Self::Contained if subtype(right.ty) == Some(element_type(left.ty)) => {
                Self::ElementContained
            }
            _ => self,
        };
        op.bind("?column?", vec![left, right], context)
    }

    pub fn bind(self, name: &str, args: Vec<Bound>, context: BindingContext) -> Result<Bound> {
        use Op::*;
        let invalid = || SqlError::new("42883", format!("unsupported function signature: {name}"));
        if multirange::operations::named(name).is_some()
            || (self == Merge && args.iter().any(|arg| matches!(arg.ty, Type::MultiRange(_))))
        {
            return multirange::operations::bind(self, Some(name), args, context);
        }
        let (ty, args) = match self {
            Construct(ty @ (Type::MultiRange(_) | Type::Int4MultiRange)) => {
                let target = multirange::component_type(ty);
                if let Some(label) = name.strip_prefix("\0variadic.") {
                    if !matches!(args.as_slice(),[arg] if matches!(arg.ty, Type::Array(element) if element.ty()==target))
                    {
                        return Err(SqlError::new(
                            "42883",
                            format!("unsupported function signature: {label}"),
                        ));
                    }
                    return Ok(Bound {
                        ty,
                        label: label.into(),
                        kind: bind::Kind::RangeCall(self, args),
                    });
                }
                if args.len() == 1
                    && (matches!(args[0].ty, Type::Unknown | Type::Text) || args[0].ty == ty)
                {
                    let mut value =
                        bind::coerce_with_context(args.into_iter().next().unwrap(), ty, context)?;
                    value.label = name.into();
                    return Ok(value);
                }
                let mismatch = match args.as_slice() {
                    [arg] if arg.ty != target => match arg.ty {
                        Type::Range(super::Kind::User(id, _)) => context
                            .enums
                            .and_then(|registry| registry.definitions.get(&id)),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(def) = mismatch {
                    let arg_name = crate::sql::regclass::quote(&def.name);
                    return Err(SqlError::new("42883", format!("function {name}({arg_name}) does not exist"))
                        .hint("No function matches the given name and argument types. You might need to add explicit type casts."));
                }
                let args = args
                    .into_iter()
                    .map(|arg| {
                        if arg.ty != target && arg.ty != Type::Unknown {
                            return Err(invalid());
                        }
                        bind::coerce_with_context(arg, target, context)
                    })
                    .collect::<Result<_>>()?;
                (ty, args)
            }
            Construct(ty) => {
                if args.len() == 1 && args[0].ty == ty {
                    let mut value = args.into_iter().next().expect("one argument");
                    value.label = name.to_owned();
                    return Ok(value);
                }
                if !(2..=3).contains(&args.len()) {
                    return Err(invalid());
                }
                let element = subtype(ty).ok_or_else(invalid)?;
                let args = args
                    .into_iter()
                    .enumerate()
                    .map(|(i, arg)| {
                        let target = if i == 2 { Type::Text } else { element };
                        if let Type::Composite(id) = target {
                            return super::composite::endpoint(arg, id, context);
                        }
                        if !implicit(arg.ty, target) {
                            return Err(invalid());
                        }
                        bind::coerce_with_context(arg, target, context)
                    })
                    .collect::<Result<_>>()?;
                (ty, args)
            }
            ContainsElement | ElementContained => {
                let idx = usize::from(self == ContainsElement);
                if args.len() != 2 || subtype(args[1 - idx].ty) != Some(element_type(args[idx].ty))
                {
                    return Err(invalid());
                }
                (Type::Bool, args)
            }
            Merge if args.len() == 1 && args[0].ty == Type::Int4MultiRange => {
                (Type::Int4Range, args)
            }
            Lower | Upper | LowerInc | UpperInc | LowerInf | UpperInf | Empty => {
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let range = match arg.ty.domain_base() {
                    ty @ (Type::Int4MultiRange | Type::MultiRange(_)) => {
                        multirange::component_type(ty)
                    }
                    other => other,
                };
                let element = subtype(range).ok_or_else(invalid)?;
                (
                    if matches!(self, Lower | Upper) {
                        element
                    } else {
                        Type::Bool
                    },
                    args,
                )
            }
            _ => {
                if args.len() != 2 || args[0].ty != args[1].ty || subtype(args[0].ty).is_none() {
                    return Err(invalid());
                }
                (
                    if matches!(self, Union | Merge | Intersect | Minus) {
                        args[0].ty
                    } else {
                        Type::Bool
                    },
                    args,
                )
            }
        };
        // Once all endpoints are bound literals, construction is immutable.
        // Leave failures for execution so an unvisited branch cannot raise.
        if matches!(
            self,
            Construct(multirange::NUMERIC)
                | Construct(Type::Range(
                    super::Kind::Numeric
                        | super::Kind::Date
                        | super::Kind::Timestamptz
                        | super::Kind::User(_, Definition::TextPattern | Definition::TextPatternC)
                ))
        ) {
            let literals = args
                .iter()
                .map(|arg| match &arg.kind {
                    bind::Kind::Literal(v) => Some(v.clone()),
                    // Numeric range literals often arrive as implicit casts from integers.
                    bind::Kind::Cast(inner, false)
                        if arg.ty == Type::Numeric
                            && matches!(inner.kind, bind::Kind::Literal(Value::Integer(_))) =>
                    {
                        bind::evaluate(arg, &[], &[], context.evaluation()).ok()
                    }
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            if let Some(value) = literals.and_then(|v| self.evaluate(&v, ty).ok()) {
                return Ok(Bound {
                    ty,
                    label: name.into(),
                    kind: bind::Kind::Literal(value),
                });
            }
        }
        Ok(Bound {
            ty,
            label: name.into(),
            kind: bind::Kind::RangeCall(self, args),
        })
    }

    pub fn evaluate(self, args: &[Value], result: Type) -> Result<Value> {
        use Op::*;
        if let Construct(ty @ (Type::MultiRange(_) | Type::Int4MultiRange)) = self {
            if matches!(args, [Value::Null]) {
                return Ok(Value::Null);
            }
            let args = match args {
                [Value::Array(array)] => array.values.as_slice(),
                _ => args,
            };
            if args.contains(&Value::Null) {
                return Err(SqlError::new(
                    "22004",
                    "multirange values cannot contain null members",
                ));
            }
            return multirange::union(args.to_vec(), ty);
        }
        if let Construct(ty) = self {
            let (li, ui) = match args.get(2) {
                None => (true, false),
                Some(Value::Null) => {
                    return Err(SqlError::new(
                        "22000",
                        "range constructor flags argument must not be null",
                    ));
                }
                Some(Value::Text(flags)) if matches!(flags.as_str(), "[]" | "[)" | "(]" | "()") => {
                    (flags.starts_with('['), flags.ends_with(']'))
                }
                _ => {
                    return Err(SqlError::new("42601", "invalid range bound flags")
                        .hint(r#"Valid values are "[]", "[)", "(]", and "()"."#));
                }
            };
            let endpoint = |v: &Value| (v != &Value::Null).then(|| v.clone());
            return construct(ty, endpoint(&args[0]), endpoint(&args[1]), li, ui);
        }
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        if let (Merge, [Value::Int4MultiRange(m)]) = (self, args) {
            return Ok(Value::Int4Range(m.merge()));
        }
        if (args.len() == 2 || self == Merge)
            && args.iter().any(|v| matches!(v, Value::MultiRange(_)))
        {
            return multirange::operations::evaluate(self, args, result);
        }
        match self {
            ContainsElement | ElementContained => {
                let idx = usize::from(self == ContainsElement);
                let v = &args[idx];
                Ok(Value::Bool(
                    bounds(&args[1 - idx])?
                        .as_deref()
                        .is_some_and(|b| b.contains_element(v)),
                ))
            }
            Lower | Upper | LowerInc | UpperInc | LowerInf | UpperInf | Empty => {
                // Ordered, normalized components put the outside endpoints
                // on the first and last range respectively.
                let integer;
                let parts = match &args[0] {
                    Value::MultiRange(parts) => parts.as_slice(),
                    Value::Int4MultiRange(m) => {
                        integer = m
                            .parts()
                            .iter()
                            .copied()
                            .map(Value::Int4Range)
                            .collect::<Vec<_>>();
                        &integer
                    }
                    _ => args,
                };
                let outer = if matches!(self, Upper | UpperInc | UpperInf) {
                    parts.last()
                } else {
                    parts.first()
                };
                let r = outer.map(bounds).transpose()?.flatten();
                let (lo, hi, flags) = r.as_deref().map(Bounds::endpoints).unwrap_or_default();
                Ok(match self {
                    Lower => lo.cloned().unwrap_or(Value::Null),
                    Upper => hi.cloned().unwrap_or(Value::Null),
                    LowerInc => Value::Bool(flags & 2 != 0),
                    UpperInc => Value::Bool(flags & 4 != 0),
                    LowerInf => Value::Bool(flags & 8 != 0),
                    UpperInf => Value::Bool(flags & 16 != 0),
                    Empty => Value::Bool(r.is_none()),
                    _ => unreachable!(),
                })
            }
            _ => self.binary(
                bounds(&args[0])?.as_deref(),
                bounds(&args[1])?.as_deref(),
                result,
            ),
        }
    }

    pub(super) fn binary(
        self,
        lhs: Option<&Bounds>,
        rhs: Option<&Bounds>,
        result: Type,
    ) -> Result<Value> {
        use Op::*;
        let range = |bounds: Option<Bounds>| {
            let Some(bounds) = bounds else {
                return match result {
                    Type::Int4Range => Ok(Value::Int4Range(int4range::Int4Range::EMPTY)),
                    Type::Range(kind) => Ok(Value::Range(Box::new(Range { kind, bounds: None }))),
                    _ => Err(SqlError::new("XX000", "invalid range output type")),
                };
            };
            let (lo, hi, flags) = bounds.endpoints();
            construct(
                result,
                lo.cloned(),
                hi.cloned(),
                flags & 2 != 0,
                flags & 4 != 0,
            )
        };
        let (Some(a), Some(b)) = (lhs, rhs) else {
            return match self {
                Contains => Ok(Value::Bool(rhs.is_none())),
                Contained => Ok(Value::Bool(lhs.is_none())),
                Merge | Union => range(lhs.or(rhs).cloned()),
                Minus => range(lhs.cloned()),
                Intersect => range(None),
                _ => Ok(Value::Bool(false)),
            };
        };
        let before = Bounds::before;
        // Continuous ranges meet exactly when one side includes the shared value.
        let touches = |a: &Bounds, b: &Bounds| matches!((&a.upper, &b.lower), (super::Upper::Finite(x, xi), Some((y, Reverse(yi)))) if x == y && xi != yi);
        let overlap = !before(a, b) && !before(b, a);
        let adjacent = touches(a, b) || touches(b, a);
        match self {
            Contains => Ok(Value::Bool(a.lower <= b.lower && a.upper >= b.upper)),
            Contained => Ok(Value::Bool(a.lower >= b.lower && a.upper <= b.upper)),
            Before => Ok(Value::Bool(before(a, b))),
            After => Ok(Value::Bool(before(b, a))),
            OverLeft => Ok(Value::Bool(a.upper <= b.upper)),
            OverRight => Ok(Value::Bool(a.lower >= b.lower)),
            Overlap => Ok(Value::Bool(overlap)),
            Adjacent => Ok(Value::Bool(adjacent)),
            Union if !(overlap || adjacent) => Err(SqlError::new(
                "22000",
                "result of range union would not be contiguous",
            )),
            // Equal numeric bounds may have different scales. PostgreSQL takes
            // ties from the right for union/merge and the left for intersection.
            Union | Merge => range(Some(Bounds {
                lower: std::cmp::min(&b.lower, &a.lower).clone(),
                upper: std::cmp::max(&a.upper, &b.upper).clone(),
            })),
            Intersect => range(overlap.then(|| Bounds {
                lower: std::cmp::max(&b.lower, &a.lower).clone(),
                upper: std::cmp::min(&a.upper, &b.upper).clone(),
            })),
            Minus if !overlap => range(lhs.cloned()),
            Minus => match (a.lower < b.lower, a.upper > b.upper) {
                (true, true) => Err(SqlError::new(
                    "22000",
                    "result of range difference would not be contiguous",
                )),
                (false, false) => range(None),
                (true, false) => {
                    let (v, Reverse(inc)) = b.lower.as_ref().unwrap();
                    range(Some(Bounds {
                        lower: a.lower.clone(),
                        upper: super::Upper::Finite(v.clone(), !*inc),
                    }))
                }
                (false, true) => {
                    let super::Upper::Finite(v, inc) = &b.upper else {
                        unreachable!()
                    };
                    range(Some(Bounds {
                        lower: Some((v.clone(), Reverse(!*inc))),
                        upper: a.upper.clone(),
                    }))
                }
            },
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sql::{Catalog, run};
    #[test]
    fn numrange_construction_and_operations() {
        let mut catalog = Catalog::default();
        for (expr, expected) in [
            ("numrange(1.10,2.2)", "[1.10,2.2)"),
            ("numrange(2,2)", "empty"),
            ("1.9 <@ numrange(1,2)", "t"),
            ("numrange(1,2) @> 2.0", "f"),
            ("numrange(2,2,'[]')", "[2,2]"),
            ("numrange(null,null,'[]')", "(,)"),
            ("numrange(1,2) -|- numrange(2,4)", "t"),
            ("numrange(1,2,'[]') && numrange(2,4)", "t"),
            ("numrange(1,2,'()') << numrange(2,4)", "t"),
            ("numrange(1,2) + numrange(2,4)", "[1,4)"),
            ("numrange(1,2) * numrange(2,4)", "empty"),
            ("numrange(0,1) + numrange(0.00,1.0)", "[0.00,1.0)"),
            (
                "range_merge(numrange(0,1),numrange(0.00,1.0))",
                "[0.00,1.0)",
            ),
            ("numrange(0,1) * numrange(0.00,1.0)", "[0,1)"),
            ("numrange(1,2,'[]') * numrange(2,4)", "[2,2]"),
            ("numrange(1,2,'[]') - numrange(2,4)", "[1,2)"),
            ("numrange(1,4) - numrange(null,2,'[]')", "(2,4)"),
            ("range_merge(numrange(null,1),numrange(3,null))", "(,)"),
            ("numrange(1,2) @> numrange(9,9)", "t"),
            ("numrange(2,2) <@ numrange(2,2)", "t"),
            ("upper_inf('empty'::numrange)", "f"),
            ("upper(null::numrange) is null", "t"),
        ] {
            let out = run(&format!("SELECT {expr}"), &mut catalog)
                .unwrap_or_else(|e| panic!("{expr}: {e:?}"));
            assert_eq!(out.rows[0][0].wire().as_deref(), Some(expected), "{expr}");
        }
        run("CREATE TABLE intervals (v numrange)", &mut catalog).unwrap();
        run(
            "INSERT INTO intervals VALUES(numrange(null,1.2,'[]'))",
            &mut catalog,
        )
        .unwrap();
        let out=run("SELECT lower(v), upper(v), lower_inc(v), upper_inc(v), lower_inf(v), upper_inf(v), isempty(v) FROM intervals",&mut catalog).unwrap();
        assert_eq!(
            out.rows[0]
                .iter()
                .map(|v| v.wire().unwrap_or_default())
                .collect::<Vec<_>>(),
            ["", "1.2", "f", "t", "t", "f", "f"]
        );
    }

    #[test]
    fn numrange_errors() {
        let mut catalog = Catalog::default();
        for (expr, code) in [
            ("numrange(2,1)", "22000"),
            ("2 -|- 3", "42883"),
            ("numrange(1,2,null)", "22000"),
            ("numrange(1,2,'zz')", "42601"),
            ("numrange(1,2)+numrange(3,4)", "22000"),
            ("numrange(1,4)-numrange(2,3)", "22000"),
            ("numrange(1::text,2)", "42883"),
        ] {
            assert_eq!(
                run(&format!("SELECT {expr}"), &mut catalog)
                    .err()
                    .unwrap()
                    .code,
                code,
                "{expr}"
            );
        }
    }
}
