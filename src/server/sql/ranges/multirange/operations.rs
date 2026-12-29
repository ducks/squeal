//! Operators for normalized multiranges backed by typed range components.
use super::*;
use crate::sql::bind::{self, Bound};

pub(in crate::sql::ranges) fn named(name: &str) -> Option<Op> {
    let (left, rest) = name.split_once('_')?;
    let (action, right) = rest.rsplit_once('_')?;
    match (left, right) {
        ("multirange", "elem") if action == "contains" => return Some(Op::ContainsElement),
        ("elem", "multirange") if action == "contained_by" => return Some(Op::ElementContained),
        ("multirange", "range" | "multirange") | ("range", "multirange") => {}
        _ => return None,
    }
    Some(match action {
        "contains" => Op::Contains,
        "contained_by" => Op::Contained,
        "overlaps" => Op::Overlap,
        "adjacent" => Op::Adjacent,
        "before" => Op::Before,
        "after" => Op::After,
        "overleft" => Op::OverLeft,
        "overright" => Op::OverRight,
        _ => return None,
    })
}

pub(in crate::sql::ranges) fn bind(
    mut op: Op,
    name: Option<&str>,
    mut args: Vec<Bound>,
    context: BindingContext,
) -> Result<Bound> {
    let invalid = || SqlError::new("42883", "incompatible multirange operands");
    let Some(ty @ Type::MultiRange(kind)) = args
        .iter()
        .map(|a| a.ty)
        .find(|ty| matches!(ty, Type::MultiRange(_)))
    else {
        return Err(invalid());
    };
    let single = Type::Range(kind.range());
    let element = kind.range().subtype();
    let result = if op == Op::Merge {
        if args.len() != 1 {
            return Err(invalid());
        }
        single
    } else {
        let [left, right] = args.as_mut_slice() else {
            return Err(invalid());
        };
        if name.is_none() {
            if op == Op::Contains && right.ty.base_type() == element {
                op = Op::ContainsElement;
            }
            if op == Op::Contained && left.ty.base_type() == element {
                op = Op::ElementContained;
            }
        }
        let set_op = matches!(op, Op::Union | Op::Intersect | Op::Minus);
        for (arg, side) in [
            (left, name.and_then(|s| s.split('_').next())),
            (right, name.and_then(|s| s.rsplit('_').next())),
        ] {
            let expected = match side {
                Some("range") => single,
                Some("multirange") => ty,
                Some("elem") => element,
                _ if set_op || arg.ty == Type::Unknown => ty,
                _ if arg.ty == ty || arg.ty == single => arg.ty,
                _ if matches!(op, Op::ContainsElement | Op::ElementContained) => element,
                _ => return Err(invalid()),
            };
            if arg.ty != Type::Unknown && arg.ty.base_type() != expected {
                return Err(invalid());
            }
            if arg.ty != expected {
                *arg = bind::coerce_with_context(arg.clone(), expected, context)?;
            }
        }
        if set_op { ty } else { Type::Bool }
    };
    Ok(Bound {
        ty: result,
        label: name.unwrap_or("?column?").into(),
        kind: bind::Kind::RangeCall(op, args),
    })
}

fn parts(input: &Value) -> &[Value] {
    match input {
        Value::MultiRange(parts) => parts,
        v if empty(v) => &[],
        v => std::slice::from_ref(v),
    }
}

fn bounds(v: &Value) -> &Bounds {
    let Value::Range(r) = v else {
        unreachable!("typed range component")
    };
    r.bounds
        .as_ref()
        .expect("normalized components are nonempty")
}

fn span(parts: &[Value]) -> Option<Bounds> {
    Some(Bounds {
        lower: bounds(parts.first()?).lower.clone(),
        upper: bounds(parts.last()?).upper.clone(),
    })
}

// A containing range must cover the whole component. Stop at the first
// possible match and retain it for subsequent components on the right.
fn contains(mut left: &[Value], right: &[Value]) -> bool {
    for b in right.iter().map(bounds) {
        while left.first().is_some_and(|a| bounds(a).before(b)) {
            left = &left[1..];
        }
        if !left
            .first()
            .is_some_and(|a| bounds(a).lower <= b.lower && bounds(a).upper >= b.upper)
        {
            return false;
        }
    }
    true
}

fn overlaps(mut left: &[Value], mut right: &[Value]) -> bool {
    while let (Some(a), Some(b)) = (left.first().map(bounds), right.first().map(bounds)) {
        if a.before(b) {
            left = &left[1..];
        } else if b.before(a) {
            right = &right[1..];
        } else {
            return true;
        }
    }
    false
}

fn difference(left: &[Value], mut right: &[Value], ty: Type) -> Result<Value> {
    let Type::MultiRange(kind) = ty else {
        return Err(SqlError::new("XX000", "invalid multirange difference type"));
    };
    let mut out = Vec::new();
    let mut emit = |bounds| {
        out.push(Value::Range(Box::new(Range {
            kind: kind.range(),
            bounds: Some(bounds),
        })))
    };
    'outer: for mut a in left.iter().map(|v| bounds(v).clone()) {
        while let Some(b) = right.first().map(bounds) {
            if a.before(b) {
                break;
            }
            if !b.before(&a) {
                // Invert inclusion at the cut. Discrete canonical ranges
                // already use [lower, upper), which the cuts preserve.
                if a.lower < b.lower {
                    let (v, Reverse(inc)) = b.lower.as_ref().expect("finite cut");
                    emit(Bounds {
                        lower: a.lower,
                        upper: Upper::Finite(v.clone(), !*inc),
                    });
                }
                if b.upper >= a.upper {
                    continue 'outer;
                }
                let Upper::Finite(v, inc) = &b.upper else {
                    unreachable!("finite cut")
                };
                a.lower = Some((v.clone(), Reverse(!*inc)));
            }
            right = &right[1..];
        }
        emit(a);
    }
    finish(out, ty)
}

pub(in crate::sql::ranges) fn evaluate(op: Op, args: &[Value], ty: Type) -> Result<Value> {
    let a = parts(&args[0]);
    if op == Op::Merge {
        return op.binary(span(a).as_ref(), None, ty);
    }
    let b = parts(&args[1]);
    match op {
        Op::ContainsElement | Op::ElementContained => {
            let (ranges, v) = if op == Op::ContainsElement {
                (a, &args[1])
            } else {
                (b, &args[0])
            };
            Ok(Value::Bool(
                ranges.iter().map(bounds).any(|r| r.contains_element(v)),
            ))
        }
        Op::Contains => Ok(Value::Bool(contains(a, b))),
        Op::Contained => Ok(Value::Bool(contains(b, a))),
        Op::Overlap => Ok(Value::Bool(overlaps(a, b))),
        Op::Union => union(a.iter().chain(b).cloned().collect(), ty),
        Op::Intersect => intersect(args[0].clone(), args[1].clone(), ty),
        Op::Minus => difference(a, b, ty),
        _ => op.binary(span(a).as_ref(), span(b).as_ref(), ty),
    }
}
