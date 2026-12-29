use super::*;
use crate::sql::bind::{self, Bound};

const NUMRANGE: Type = Type::Range(Kind::Numeric);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Construct,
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
        Some(match name {
            "numrange" => Self::Construct,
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
            _ => return None,
        })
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

    pub fn for_types(self, left: Type, right: Type) -> Self {
        match self {
            Self::Contains if right.is_numeric() => Self::ContainsElement,
            Self::Contained if left.is_numeric() => Self::ElementContained,
            _ => self,
        }
    }

    pub fn bind(self, name: &str, args: Vec<Bound>) -> Result<Bound> {
        use Op::*;
        let invalid = || SqlError::new("42883", format!("unsupported function signature: {name}"));
        let (ty, args) = match self {
            Construct => {
                if !(2..=3).contains(&args.len()) {
                    return Err(invalid());
                }
                let args = args
                    .into_iter()
                    .enumerate()
                    .map(|(i, arg)| {
                        let target = match (i, arg.ty.string_cast_type()) {
                            (
                                0 | 1,
                                Type::Unknown
                                | Type::Int2
                                | Type::Int4
                                | Type::Int8
                                | Type::Numeric,
                            ) => Type::Numeric,
                            (2, Type::Unknown | Type::Text) => Type::Text,
                            _ => return Err(invalid()),
                        };
                        bind::coerce(arg, target)
                    })
                    .collect::<Result<_>>()?;
                (NUMRANGE, args)
            }
            ContainsElement | ElementContained => {
                let idx = usize::from(self == ContainsElement);
                if args.len() != 2 || !args[idx].ty.is_numeric() || args[1 - idx].ty != NUMRANGE {
                    return Err(invalid());
                }
                (Type::Bool, args)
            }
            Lower | Upper | LowerInc | UpperInc | LowerInf | UpperInf | Empty => {
                let [
                    Bound {
                        ty: Type::Range(kind),
                        ..
                    },
                ] = args.as_slice()
                else {
                    return Err(invalid());
                };
                (
                    if matches!(self, Lower | Upper) {
                        kind.subtype()
                    } else {
                        Type::Bool
                    },
                    args,
                )
            }
            _ => {
                if args.len() != 2 || args.iter().any(|a| a.ty != NUMRANGE) {
                    return Err(invalid());
                }
                (
                    if matches!(self, Union | Merge | Intersect | Minus) {
                        NUMRANGE
                    } else {
                        Type::Bool
                    },
                    args,
                )
            }
        };
        Ok(Bound {
            ty,
            label: name.into(),
            kind: bind::Kind::RangeCall(self, args),
        })
    }

    pub fn evaluate(self, args: &[Value]) -> Result<Value> {
        use Op::*;
        if self == Construct {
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
            let range = Kind::Numeric.canonical(endpoint(&args[0]), endpoint(&args[1]), li, ui)?;
            return Ok(Value::Range(Box::new(range)));
        }
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        match args {
            [Value::Range(r), v @ Value::Numeric(_)] | [v @ Value::Numeric(_), Value::Range(r)] => {
                Ok(Value::Bool(r.bounds.as_ref().is_some_and(|b| {
                    let (lo, hi, flags) = b.endpoints();
                    lo.is_none_or(|x| x < v || x == v && flags & 2 != 0)
                        && hi.is_none_or(|x| x > v || x == v && flags & 4 != 0)
                })))
            }
            [Value::Range(r)] => {
                let (lo, hi, flags) = r.bounds.as_ref().map(Bounds::endpoints).unwrap_or_default();
                Ok(match self {
                    Lower => lo.cloned().unwrap_or(Value::Null),
                    Upper => hi.cloned().unwrap_or(Value::Null),
                    LowerInc => Value::Bool(flags & 2 != 0),
                    UpperInc => Value::Bool(flags & 4 != 0),
                    LowerInf => Value::Bool(flags & 8 != 0),
                    UpperInf => Value::Bool(flags & 16 != 0),
                    Empty => Value::Bool(r.bounds.is_none()),
                    _ => unreachable!(),
                })
            }
            [Value::Range(a), Value::Range(b)] => self.binary(&a.bounds, &b.bounds),
            _ => Err(SqlError::new("XX000", "invalid range arguments")),
        }
    }

    fn binary(self, lhs: &Option<Bounds>, rhs: &Option<Bounds>) -> Result<Value> {
        use Op::*;
        let range = |bounds| {
            Value::Range(Box::new(Range {
                kind: Kind::Numeric,
                bounds,
            }))
        };
        let (Some(a), Some(b)) = (lhs, rhs) else {
            return Ok(match self {
                Contains => Value::Bool(rhs.is_none()),
                Contained => Value::Bool(lhs.is_none()),
                Merge | Union => range(lhs.as_ref().or(rhs.as_ref()).cloned()),
                Minus => range(lhs.clone()),
                Intersect => range(None),
                _ => Value::Bool(false),
            });
        };
        let before = |a: &Bounds, b: &Bounds| match (&a.upper, &b.lower) {
            (super::Upper::Finite(x, xi), Some((y, Reverse(yi)))) => {
                x < y || (x == y && !(*xi && *yi))
            }
            _ => false,
        };
        // Continuous ranges meet exactly when one side includes the shared value.
        let touches = |a: &Bounds, b: &Bounds| matches!((&a.upper, &b.lower), (super::Upper::Finite(x, xi), Some((y, Reverse(yi)))) if x == y && xi != yi);
        let overlap = !before(a, b) && !before(b, a);
        let adjacent = touches(a, b) || touches(b, a);
        Ok(match self {
            Contains => Value::Bool(a.lower <= b.lower && a.upper >= b.upper),
            Contained => Value::Bool(a.lower >= b.lower && a.upper <= b.upper),
            Before => Value::Bool(before(a, b)),
            After => Value::Bool(before(b, a)),
            OverLeft => Value::Bool(a.upper <= b.upper),
            OverRight => Value::Bool(a.lower >= b.lower),
            Overlap => Value::Bool(overlap),
            Adjacent => Value::Bool(adjacent),
            Union if !(overlap || adjacent) => {
                return Err(SqlError::new(
                    "22000",
                    "result of range union would not be contiguous",
                ));
            }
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
            Minus if !overlap => range(lhs.clone()),
            Minus => match (a.lower < b.lower, a.upper > b.upper) {
                (true, true) => {
                    return Err(SqlError::new(
                        "22000",
                        "result of range difference would not be contiguous",
                    ));
                }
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
        })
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
