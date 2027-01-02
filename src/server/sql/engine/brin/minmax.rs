use super::*;
use crate::sql::{discovery::Kind as K, order::compare};

// Names, operator class OIDs and input type OIDs from pg_opclass in 18.7.
const CLASSES: &[(&str, i64, i32)] = &[
    ("inet_inclusion_ops", 10130, 869),
    ("box_inclusion_ops", 10163, 603),
    ("range_inclusion_ops", 10159, 3831),
    ("bytea_minmax_ops", 10092, 17),
    ("char_minmax_ops", 10094, 18),
    ("name_minmax_ops", 10096, 19),
    ("int8_minmax_ops", 10098, 20),
    ("int2_minmax_ops", 10101, 21),
    ("int4_minmax_ops", 10104, 23),
    ("text_minmax_ops", 10107, 25),
    ("oid_minmax_ops", 10109, 26),
    ("tid_minmax_ops", 10112, 27),
    ("float4_minmax_ops", 10115, 700),
    ("float8_minmax_ops", 10118, 701),
    ("macaddr_minmax_ops", 10121, 829),
    ("macaddr8_minmax_ops", 10124, 774),
    ("inet_minmax_ops", 10127, 869),
    ("bpchar_minmax_ops", 10131, 1042),
    ("time_minmax_ops", 10133, 1083),
    ("date_minmax_ops", 10136, 1082),
    ("timestamp_minmax_ops", 10139, 1114),
    ("timestamptz_minmax_ops", 10142, 1184),
    ("interval_minmax_ops", 10145, 1186),
    ("timetz_minmax_ops", 10148, 1266),
    ("bit_minmax_ops", 10151, 1560),
    ("varbit_minmax_ops", 10152, 1562),
    ("numeric_minmax_ops", 10153, 1700),
    ("uuid_minmax_ops", 10156, 2950),
    ("pg_lsn_minmax_ops", 10160, 3220),
    ("int8_minmax_multi_ops", 10099, 20),
    ("int2_minmax_multi_ops", 10102, 21),
    ("int4_minmax_multi_ops", 10105, 23),
    ("oid_minmax_multi_ops", 10110, 26),
    ("tid_minmax_multi_ops", 10114, 27),
    ("float4_minmax_multi_ops", 10116, 700),
    ("float8_minmax_multi_ops", 10119, 701),
    ("macaddr_minmax_multi_ops", 10122, 829),
    ("macaddr8_minmax_multi_ops", 10125, 774),
    ("inet_minmax_multi_ops", 10128, 869),
    ("time_minmax_multi_ops", 10134, 1083),
    ("date_minmax_multi_ops", 10137, 1082),
    ("timestamp_minmax_multi_ops", 10140, 1114),
    ("timestamptz_minmax_multi_ops", 10143, 1184),
    ("interval_minmax_multi_ops", 10146, 1186),
    ("timetz_minmax_multi_ops", 10149, 1266),
    ("numeric_minmax_multi_ops", 10154, 1700),
    ("uuid_minmax_multi_ops", 10157, 2950),
    ("pg_lsn_minmax_multi_ops", 10161, 3220),
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    pub(super) column: usize,
    pub(super) oid: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    values_per_range: Option<u16>,
}

impl Key {
    fn multi(&self) -> bool {
        CLASSES
            .iter()
            .any(|c| c.1 == self.oid && c.0.ends_with("_minmax_multi_ops"))
    }
    pub(super) fn inclusion(&self) -> bool {
        matches!(self.oid, 10130 | 10159 | 10163)
    }
    pub(super) fn resolve(table: &Table, column: usize, class: Option<&BrinClass>) -> Result<Self> {
        let ty = table
            .columns
            .get(column)
            .ok_or_else(|| limit("invalid BRIN minmax column"))?
            .ty;
        let name = class.map_or("", |c| c.name.as_str());
        let options = class.map_or(&[][..], |c| c.options.as_slice());
        let values_per_range = if name.ends_with("_minmax_multi_ops") {
            multi::options(options)?
        } else if !options.is_empty() {
            return Err(SqlError::new(
                "0A000",
                "minmax operator class options are unsupported",
            ));
        } else {
            None
        };
        let input = match ty.oid() {
            3904 | 3906 => 3831,
            1043 => 25,
            650 => 869,
            t => t,
        };
        let (_, oid, expected) = CLASSES
            .iter()
            .copied()
            .find(|&(n, _, t)| {
                if name.is_empty() {
                    input == t
                } else {
                    n == name
                }
            })
            .ok_or_else(|| {
                if name.is_empty() {
                    SqlError::new("0A000", "unsupported default BRIN operator class")
                } else {
                    SqlError::new(
                        "42704",
                        format!(
                            r#"operator class "{name}" does not exist for access method "brin""#
                        ),
                    )
                }
            })?;
        if input != expected {
            return Err(SqlError::new(
                "42804",
                format!(
                    r#"operator class "{name}" does not accept data type {}"#,
                    ty.display_name()
                ),
            ));
        }
        Ok(Self {
            column,
            oid,
            values_per_range,
        })
    }
    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        if !CLASSES.iter().any(|c| c.1 == self.oid) {
            return Err(limit("invalid BRIN minmax class"));
        }
        Self::resolve(table, self.column, Some(&self.class()))?;
        Ok(())
    }
    pub(super) fn class(&self) -> BrinClass {
        BrinClass {
            name: CLASSES
                .iter()
                .find(|c| c.1 == self.oid)
                .expect("validated class")
                .0
                .into(),
            options: self
                .values_per_range
                .into_iter()
                .map(|n| ("values_per_range".into(), n.to_string()))
                .collect(),
        }
    }
    pub(super) fn render(&self, column: String) -> String {
        if self.multi() {
            let suffix = self
                .values_per_range
                .map_or_else(String::new, |n| format!(" (values_per_range='{n}')"));
            format!("{column} {}{suffix}", self.class().name)
        } else if self.oid == 10127 {
            format!("{column} inet_minmax_ops")
        } else {
            column
        }
    }
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bounds {
    pub(super) has_nulls: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) included: Option<Box<inclusion::Inclusion>>,
    values: Option<Box<(Value, Value)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spans: Option<Box<multi::Intervals>>,
}
fn canonical(value: &Value) -> Result<std::borrow::Cow<'_, Value>> {
    use std::borrow::Cow;
    Ok(match value {
        Value::Scalar(K::Cidr, s) => Cow::Owned(Value::Inet(crate::sql::inet::input(s)?)),
        Value::Scalar(K::Bpchar, s) => Cow::Owned(Value::Text(s.trim_end_matches(' ').into())),
        _ => Cow::Borrowed(value),
    })
}
fn constant_cast(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) => true,
        Kind::Cast(arg, _)
            if matches!(
                expr.ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Float4
                    | Type::Float8
                    | Type::Bit(_)
                    | Type::Varbit(_)
            ) =>
        {
            constant_cast(arg)
        }
        _ => false,
    }
}
fn widens(from: Type, to: Type) -> bool {
    matches!(
        (from, to),
        (Type::Int2, Type::Int4 | Type::Int8)
            | (Type::Int4, Type::Int8)
            | (Type::Float4, Type::Float8)
            | (Type::Bit(_) | Type::Varbit(_), Type::Varbit(None))
    )
}
fn compare_bound(bound: &Value, literal: &Value) -> std::cmp::Ordering {
    if let (Value::Float4(a), Value::Float8(_)) = (bound, literal) {
        let wide = crate::sql::float8::Float8::new(f64::from(a.get()));
        return compare(&Value::Float8(wide), literal);
    }
    compare(bound, literal)
}
impl Bounds {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self
                .included
                .as_deref()
                .map_or(0, inclusion::Inclusion::bytes)
            + self.spans.as_deref().map_or(0, multi::Intervals::bytes)
            + self.values.as_ref().map_or(0, |pair| {
                std::mem::size_of::<(Value, Value)>() + pair.0.bytes() + pair.1.bytes()
            })
    }
    fn add(&mut self, value: &Value) -> Result<()> {
        if value == &Value::Null {
            self.has_nulls = true;
            return Ok(());
        }
        let value = canonical(value)?;
        if let Some(pair) = &mut self.values {
            if compare(&value, &pair.0).is_lt() {
                pair.0 = value.into_owned();
            } else if compare(&value, &pair.1).is_gt() {
                pair.1 = value.into_owned();
            }
        } else {
            let value = value.into_owned();
            self.values = Some(Box::new((value.clone(), value)));
        }
        Ok(())
    }
    fn matches(&self, op: &str, value: Option<&Value>) -> bool {
        if op == "is null" {
            return self.has_nulls;
        }
        if let Some(spans) = &self.spans {
            return spans.any(|pair| Self::overlaps(pair, op, value));
        }
        let Some(pair) = &self.values else {
            return false;
        };
        Self::overlaps(pair, op, value)
    }
    fn overlaps(pair: &(Value, Value), op: &str, value: Option<&Value>) -> bool {
        let Some(value) = value else {
            return true;
        };
        // Mixed timestamp probes depend on the session zone. Keep all
        // non-null ranges for the heap's zone-aware recheck.
        if matches!(
            (&pair.0, value),
            (Value::Timestamp(_), Value::Timestamptz(_))
                | (Value::Timestamptz(_), Value::Timestamp(_))
        ) {
            return true;
        }
        match op {
            "=" => !compare_bound(&pair.0, value).is_gt() && !compare_bound(&pair.1, value).is_lt(),
            "<" => compare_bound(&pair.0, value).is_lt(),
            "<=" => !compare_bound(&pair.0, value).is_gt(),
            ">" => compare_bound(&pair.1, value).is_gt(),
            ">=" => !compare_bound(&pair.1, value).is_lt(),
            _ => true,
        }
    }
}
impl Summary {
    pub(super) fn add_extrema(
        &mut self,
        keys: &[Key],
        row: &[Value],
        available: &mut usize,
    ) -> Result<()> {
        let exceeded = || limit("BRIN minmax index exceeds memory budget");
        if self.extrema.is_empty() {
            let size = std::mem::size_of::<Summary>() + keys.len() * std::mem::size_of::<Bounds>();
            *available = available.checked_sub(size).ok_or_else(exceeded)?;
            self.extrema.resize_with(keys.len(), Bounds::default);
        }
        for (key, bounds) in keys.iter().zip(&mut self.extrema) {
            let before = bounds.bytes();
            let value = row
                .get(key.column)
                .ok_or_else(|| limit("invalid BRIN row"))?;
            if key.multi() && *value != Value::Null {
                bounds.spans.get_or_insert_with(Default::default).add(
                    canonical(value)?.into_owned(),
                    usize::from(key.values_per_range.unwrap_or(32)),
                );
            } else if key.inclusion() && *value != Value::Null {
                bounds
                    .included
                    .get_or_insert_with(Default::default)
                    .add(value);
            } else {
                bounds.add(value)?;
            }
            *available = (*available + before)
                .checked_sub(bounds.bytes())
                .ok_or_else(exceeded)?;
        }
        Ok(())
    }
}
impl<'a> Probe<'a> {
    pub(super) fn minmax(table: &'a Table, predicate: &Bound, seqscan: bool) -> Option<Self> {
        let (left, op, value) = match &predicate.kind {
            Kind::Binary(op, left, right)
                if matches!(op.as_str(), "=" | "<" | "<=" | ">" | ">=")
                    && (left.ty.oid() == right.ty.oid()
                        || matches!(
                            (left.ty, right.ty),
                            // Integer widths share Value::Integer and have a common total order.
                            (
                                Type::Int2 | Type::Int4 | Type::Int8,
                                Type::Int2 | Type::Int4 | Type::Int8
                            ) | (Type::Timestamp(_), Type::Timestamptz(_))
                                | (Type::Timestamptz(_), Type::Timestamp(_))
                        )) =>
            {
                let value = match &right.kind {
                    Kind::Literal(v) => canonical(v).ok()?,
                    Kind::Cast(..) if constant_cast(right) => std::borrow::Cow::Owned(
                        bind::evaluate(right, &[], &[], EvaluationContext::default()).ok()?,
                    ),
                    _ => return None,
                };
                (left, op.as_str(), Some(value))
            }
            Kind::Is(left, None, negative) => (
                left,
                if *negative { "is not null" } else { "is null" },
                None,
            ),
            _ => return None,
        };
        let key = match &left.kind {
            Kind::Network(name, args)
                if name == "inet" && args.len() == 1 && args[0].ty == Type::Scalar(K::Cidr) =>
            {
                &args[0]
            }
            Kind::Cast(arg, _)
                if widens(arg.ty, left.ty)
                    || (left.ty == Type::Scalar(K::Bpchar)
                        && matches!(arg.ty, Type::Character(_))) =>
            {
                arg
            }
            _ => left,
        };
        let Kind::Column(slot) = key.kind else {
            return None;
        };
        let (index, pos) = table.brin_indexes.iter().find_map(|index| {
            index
                .minmax
                .iter()
                .position(|k| k.column == slot && !k.inclusion())
                .map(|pos| (index, pos))
        })?;
        let candidates = index
            .ranges
            .iter()
            .map(|r| r.pending || r.extrema[pos].matches(op, value.as_deref()))
            .collect();
        Self::choose(index, candidates, seqscan)
    }
}

#[test]
fn bounds_prune_outside_the_interval_and_recovery_rejects_stale_values() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE log (a text, b integer)", &mut catalog).unwrap();
    run(
        "INSERT INTO log VALUES ('a',20),('c',50),('d',NULL)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX idx ON log USING brin(a,b)", &mut catalog).unwrap();
    let table = &catalog.tables["log"];
    let mut index = table.brin_indexes[0].clone();
    index.validate(table).unwrap();
    let bounds = &index.ranges[0].extrema[1];
    assert!(bounds.matches("is null", None));
    assert!(bounds.matches("=", Some(&Value::Integer(30))));
    assert!(!bounds.matches("<", Some(&Value::Integer(20))));
    assert!(!bounds.matches(">", Some(&Value::Integer(50))));
    index.ranges[0].extrema[1].values = None;
    assert!(index.validate(table).is_err());
    let mut index = table.brin_indexes[0].clone();
    index.minmax[0].oid = 0;
    assert!(index.validate(table).is_err());
}
