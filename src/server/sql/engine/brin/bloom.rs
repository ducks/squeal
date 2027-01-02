use super::*;
use crate::sql::{clock_types, discovery::Kind as K, hash_functions as hash, parser::BrinClass};
use hash_partition::lookup;

// pg_opclass and input type OIDs from the pinned PostgreSQL 18.7 catalogs.
const CLASSES: &[(&str, i64, i32)] = &[
    ("bytea_bloom_ops", 10093, 17),
    ("char_bloom_ops", 10095, 18),
    ("name_bloom_ops", 10097, 19),
    ("int8_bloom_ops", 10100, 20),
    ("int2_bloom_ops", 10103, 21),
    ("int4_bloom_ops", 10106, 23),
    ("text_bloom_ops", 10108, 25),
    ("oid_bloom_ops", 10111, 26),
    ("float4_bloom_ops", 10117, 700),
    ("float8_bloom_ops", 10120, 701),
    ("macaddr_bloom_ops", 10123, 829),
    ("macaddr8_bloom_ops", 10126, 774),
    ("inet_bloom_ops", 10129, 869),
    ("bpchar_bloom_ops", 10132, 1042),
    ("time_bloom_ops", 10135, 1083),
    ("date_bloom_ops", 10138, 1082),
    ("timestamp_bloom_ops", 10141, 1114),
    ("timestamptz_bloom_ops", 10144, 1184),
    ("interval_bloom_ops", 10147, 1186),
    ("timetz_bloom_ops", 10150, 1266),
    ("numeric_bloom_ops", 10155, 1700),
    ("uuid_bloom_ops", 10158, 2950),
    ("pg_lsn_bloom_ops", 10162, 3220),
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    pub(super) column: usize,
    pub(super) class: BrinClass,
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    bits: Vec<u8>,
    has_nulls: bool,
}

pub(super) struct Shape {
    bytes: usize,
    hashes: usize,
}

impl Shape {
    fn positions(&self, h: u64) -> impl Iterator<Item = (usize, u8)> {
        let first = h as u32 as usize;
        let stride = (h >> 32) as usize | 1;
        (0..self.hashes).map(move |i| {
            let pos = first.wrapping_add(i.wrapping_mul(stride)) % (self.bytes * 8);
            (pos / 8, 1u8 << (pos % 8))
        })
    }
}

impl Key {
    fn class(&self) -> Result<(i64, i32)> {
        CLASSES
            .iter()
            .find_map(|&(name, oid, input)| (name == self.class.name).then_some((oid, input)))
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!(
                        r#"operator class "{}" does not exist for access method "brin""#,
                        self.class.name
                    ),
                )
            })
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        let ty = table
            .columns
            .get(self.column)
            .ok_or_else(|| limit("invalid BRIN Bloom column"))?
            .ty;
        let (_, input) = self.class()?;
        if ty.oid() != input && !matches!((ty.oid(), input), (650, 869) | (1043, 25)) {
            return Err(SqlError::new(
                "42804",
                format!(
                    r#"operator class "{}" does not accept data type {}"#,
                    self.class.name,
                    ty.display_name()
                ),
            ));
        }
        Ok(())
    }

    pub(super) fn shape(&self, pages: u32) -> Result<Shape> {
        let mut distinct = -0.1;
        let mut rate = 0.01;
        for (i, (name, raw)) in self.class.options.iter().enumerate() {
            if self.class.options[..i].iter().any(|(prev, _)| prev == name) {
                return Err(SqlError::new(
                    "22023",
                    format!(r#"parameter "{name}" specified more than once"#),
                ));
            }
            let (target, min, max) = match name.as_str() {
                "n_distinct_per_range" => (&mut distinct, -1., i32::MAX as f64),
                "false_positive_rate" => (&mut rate, 0.0001, 0.25),
                _ => {
                    return Err(SqlError::new(
                        "22023",
                        format!(r#"unrecognized parameter "{name}""#),
                    ));
                }
            };
            let n = raw.parse::<f64>().map_err(|_| {
                SqlError::new(
                    "22023",
                    format!(r#"invalid value for floating point option "{name}": {raw}"#),
                )
            })?;
            if !(min..=max).contains(&n) {
                return Err(SqlError::new(
                    "22023",
                    format!(r#"value {raw} out of bounds for option "{name}""#),
                )
                .detail(format!(
                    r#"Valid values are between "{min:.6}" and "{max:.6}"."#
                )));
            }
            *target = n;
        }
        let max = 291.0 * f64::from(pages);
        if distinct < 0. {
            distinct *= -max;
        }
        let n = distinct.clamp(16., max).floor();
        let ln2 = std::f64::consts::LN_2;
        let bytes = ((-n * rate.ln() / (ln2 * ln2)).ceil() as usize).div_ceil(8);
        if bytes > 8144 {
            return Err(limit("BRIN Bloom filter exceeds one page"));
        }
        let hashes = (ln2 * (bytes * 8) as f64 / n).round() as usize;
        Ok(Shape { bytes, hashes })
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.class.name.len()
            + self
                .class
                .options
                .iter()
                .map(|(k, v)| std::mem::size_of::<(String, String)>() + k.len() + v.len())
                .sum::<usize>()
    }

    fn hash(&self, v: &Value) -> Result<u64> {
        Ok(match v {
            Value::Integer(n) | Value::Timestamp(n) | Value::Timestamptz(n) => hash::int(*n, 0),
            Value::Byte(b) => hash::int(i64::from(*b), 0),
            Value::Bytes(bytes) => lookup(bytes, 0),
            Value::Text(s) if self.class.name == "bpchar_bloom_ops" => {
                lookup(s.trim_end_matches(' ').as_bytes(), 0)
            }
            Value::Text(s) => lookup(s.as_bytes(), 0),
            Value::Scalar(K::Bpchar, s) => lookup(s.trim_end_matches(' ').as_bytes(), 0),
            Value::Scalar(K::Macaddr | K::Macaddr8, s) => lookup(s.as_bytes(), 0),
            Value::Scalar(K::Cidr, s) => lookup(&crate::sql::inet::input(s)?.binary(), 0),
            Value::Inet(ip) => lookup(&ip.binary(), 0),
            Value::Float4(n) => hash::float(n.get().into(), 0),
            Value::Float8(n) => hash::float(n.get(), 0),
            Value::Date(n) => hash::int(i64::from(*n), 0),
            Value::Scalar(k @ (K::Time | K::Interval), s) => {
                hash::int(clock_types::hash_micros(*k, s)?, 0)
            }
            Value::Timetz(t) => hash::int(t.micros, 0) ^ hash::int(i64::from(t.east), 0),
            Value::Numeric(n) => lookup(&n.equality_key(), 0),
            Value::Uuid(v) => lookup(v.as_bytes(), 0),
            Value::PgLsn(v) => hash::int(*v as i64, 0),
            _ => return Err(limit("invalid BRIN Bloom datum")),
        })
    }
}

impl Filter {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.bits.len()
    }

    pub(super) fn add(
        &mut self,
        key: &Key,
        shape: &Shape,
        row: &[Value],
        budget: &mut usize,
    ) -> Result<()> {
        let value = row
            .get(key.column)
            .ok_or_else(|| limit("invalid BRIN Bloom row"))?;
        if matches!(value, Value::Null) {
            self.has_nulls = true;
            return Ok(());
        }
        if self.bits.is_empty() {
            *budget = budget
                .checked_sub(shape.bytes)
                .ok_or_else(|| limit("BRIN Bloom index exceeds memory budget"))?;
            self.bits.resize(shape.bytes, 0);
        }
        for (byte, mask) in shape.positions(key.hash(value)?) {
            self.bits[byte] |= mask;
        }
        Ok(())
    }
}

impl Definition {
    pub(in crate::sql::engine) fn columns(&self) -> Vec<usize> {
        if !self.minmax.is_empty() {
            self.minmax.iter().map(|k| k.column).collect()
        } else if self.bloom.is_empty() {
            vec![self.column]
        } else {
            self.bloom.iter().map(|k| k.column).collect()
        }
    }
    pub(in crate::sql::engine) fn classes(&self) -> Vec<BrinClass> {
        if !self.minmax.is_empty() {
            return self.minmax.iter().map(|k| k.class()).collect();
        }
        self.bloom.iter().map(|k| k.class.clone()).collect()
    }
    pub(in crate::sql::engine) fn class_oid(&self, pos: usize) -> Option<i64> {
        if let Some(key) = self.minmax.get(pos) {
            return Some(key.oid);
        }
        Some(self.bloom.get(pos)?.class().ok()?.0)
    }
    pub(in crate::sql::engine) fn keys(&self, column: impl Fn(usize) -> String) -> Vec<String> {
        if !self.minmax.is_empty() {
            return self
                .minmax
                .iter()
                .map(|k| k.render(column(k.column)))
                .collect();
        }
        if self.bloom.is_empty() {
            return vec![column(self.column)];
        }
        self.bloom
            .iter()
            .map(|key| {
                let mut sql = format!("{} {}", column(key.column), key.class.name);
                if !key.class.options.is_empty() {
                    let options = key
                        .class
                        .options
                        .iter()
                        .map(|(k, v)| format!("{k}='{v}'"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    sql.push_str(&format!(" ({options})"));
                }
                sql
            })
            .collect()
    }
}

impl<'a> Probe<'a> {
    pub(super) fn bloom(table: &'a Table, predicate: &Bound, seqscan: bool) -> Option<Self> {
        let (column, value, negated) = match &predicate.kind {
            Kind::Binary(op, left, right) if op == "=" && left.ty.oid() == right.ty.oid() => {
                // These implicit coercions preserve the Bloom hash, including
                // the network mask length and bpchar's trailing-space rule.
                let key = match &left.kind {
                    Kind::Network(name, args)
                        if name == "inet"
                            && left.ty == Type::Inet
                            && args.len() == 1
                            && args[0].ty == Type::Scalar(K::Cidr) =>
                    {
                        &args[0]
                    }
                    Kind::Cast(inner, _)
                        if left.ty == Type::Scalar(K::Bpchar)
                            && matches!(inner.ty, Type::Character(_)) =>
                    {
                        inner
                    }
                    _ => left,
                };
                let (Kind::Column(slot), Kind::Literal(value)) = (&key.kind, &right.kind) else {
                    return None;
                };
                (*slot, Some(value), false)
            }
            Kind::Is(left, None, negated) => {
                let Kind::Column(slot) = left.kind else {
                    return None;
                };
                (slot, None, *negated)
            }
            _ => return None,
        };
        let (index, pos, key) = table.brin_indexes.iter().find_map(|idx| {
            idx.bloom
                .iter()
                .enumerate()
                .find_map(|(i, key)| (key.column == column).then_some((idx, i, key)))
        })?;
        let shape = key.shape(index.pages_per_range.unwrap_or(128)).ok()?;
        let hash = if let Some(v) = value {
            Some(key.hash(v).ok()?)
        } else {
            None
        };
        let candidates: Vec<_> = index
            .ranges
            .iter()
            .map(|range| {
                let filter = &range.filters[pos];
                range.pending
                    || match hash {
                        Some(h) => {
                            !filter.bits.is_empty()
                                && shape
                                    .positions(h)
                                    .all(|(byte, mask)| filter.bits[byte] & mask != 0)
                        }
                        None if negated => !filter.bits.is_empty(),
                        None => filter.has_nulls,
                    }
            })
            .collect();
        Self::choose(index, candidates, seqscan)
    }
}

#[test]
fn filters_are_rebuilt_on_delta_recovery_and_never_hide_equal_values() {
    use crate::sql::run;
    let mut before = Catalog::default();
    run(
        "CREATE TABLE logging(i integer, score numeric)",
        &mut before,
    )
    .unwrap();
    run("INSERT INTO logging VALUES(8,2.50),(6,NULL)", &mut before).unwrap();
    run("CREATE INDEX ix ON logging USING brin(i int4_bloom_ops,score numeric_bloom_ops) WITH(pages_per_range=1)",&mut before).unwrap();
    let mut after = before.clone();
    run("INSERT INTO logging VALUES(9,2.5)", &mut after).unwrap();
    let slot = &after.tables["logging"].brin_indexes[0];
    let filter = &slot.ranges[0].filters[1];
    let key = &slot.bloom[1];
    let shape = key.shape(1).unwrap();
    let hash = key.hash(&after.tables["logging"].rows[0][1]).unwrap();
    assert_eq!(hash, key.hash(&after.tables["logging"].rows[2][1]).unwrap());
    assert!(
        shape
            .positions(hash)
            .all(|(byte, mask)| filter.bits[byte] & mask != 0)
    );
    assert!(filter.has_nulls);
    after.delta_from(&before, 1).apply(&before).unwrap();
    for n in 0..4 {
        let mut damaged = after.clone();
        let index = &mut damaged.tables.get_mut("logging").unwrap().brin_indexes[0];
        match n {
            0 => index.ranges[0].filters[1].bits.fill(0),
            1 => index.ranges[0].filters[1].has_nulls = false,
            2 => index.bloom[0].column = 1,
            _ => index.bloom[1].class.name = "int8_bloom_ops".into(),
        }
        assert!(damaged.validate().is_err());
        assert!(damaged.delta_from(&before, 1).apply(&before).is_err());
    }
}
