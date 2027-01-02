// Two-column integer and text statistics. Attribute numbers remain physical across
// dropped columns, and each ANALYZE samples the current transaction's rows.
use super::*;
use crate::sql::array::{Array, Dimension, Element};
use crate::sql::parser::StatisticsKind;
// Preserve the serialized representation of existing integer samples.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Sample {
    Integer(i64),
    Text(String),
}
type Key = [Option<Sample>; 2];
fn text_bytes(key: &Key) -> usize {
    key.iter()
        .flatten()
        .map(|v| match v {
            Sample::Integer(_) => 0,
            Sample::Text(s) => s.len(),
        })
        .sum()
}

const TARGET: usize = 100;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    summary: Option<Summary>,
    #[serde(default)]
    concat: bool,
    // Composite attribute position is one-based, like Record::field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field: Option<(String, usize, bool)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
    name: String,
    pub(super) table: u32,
    owner: u32,
    pub(super) keys: [usize; 2],
    total: usize,
    common: Vec<(Key, usize)>,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    distinct: usize,
    // Numerators of the two directed dependencies. Each group of equal
    // determinants contributes only when it contains one distinct pair.
    support: [usize; 2],
}

impl Summary {
    fn collect(pairs: &[(Key, usize)]) -> Self {
        let support = [0, 1].map(|slot| {
            let mut groups = BTreeMap::new();
            for (key, count) in pairs {
                groups
                    .entry(&key[slot])
                    .and_modify(|n| *n = 0usize)
                    .or_insert(*count);
            }
            groups.into_values().sum()
        });
        Self {
            distinct: pairs.len(),
            support,
        }
    }
}

impl Entry {
    fn expression(&self) -> bool {
        self.concat || self.field.is_some()
    }

    // With no histogram for the tail, estimate a missing pair as a
    // singleton unless the MCV list accounts for every sampled row.
    pub(super) fn estimate(
        &self,
        oid: u32,
        mut slots: [usize; 2],
        mut keys: [i64; 2],
    ) -> Option<usize> {
        if slots[0] > slots[1] {
            slots.swap(0, 1);
            keys.swap(0, 1)
        }
        if self.expression() || oid != self.table || slots != self.keys || self.total == 0 {
            return None;
        }
        let mut remaining = self.total;
        let requested = keys.map(|key| Some(Sample::Integer(key)));
        for (pair, n) in &self.common {
            if *pair == requested {
                return Some(*n);
            }
            remaining -= n;
        }
        Some(usize::from(remaining != 0))
    }
    pub(super) fn bytes(&self) -> usize {
        192 + self.name.len()
            + self
                .common
                .iter()
                .map(|(key, _)| text_bytes(key))
                .sum::<usize>()
            + std::mem::size_of_val(self.common.as_slice())
    }
    fn positions(&self, t: &Table) -> Result<[usize; 2]> {
        let mut out = [0; 2];
        for (slot, key) in out.iter_mut().zip(self.keys) {
            *slot = t
                .columns
                .iter()
                .enumerate()
                .position(|(i, c)| {
                    t.physical_slot(i) == key
                        && if self.field.is_some() {
                            matches!(c.ty, Type::Composite(_))
                        } else {
                            matches!(
                                c.ty,
                                Type::Int2
                                    | Type::Int4
                                    | Type::Int8
                                    | Type::Text
                                    | Type::Varchar(_)
                            )
                        }
                })
                .ok_or_else(|| {
                    SqlError::new("0A000", "statistics require integer or text columns")
                })?;
        }
        if self.concat
            && !out
                .iter()
                .any(|&slot| matches!(t.columns[slot].ty, Type::Text))
        {
            return Err(SqlError::new(
                "0A000",
                "concatenation statistics need a text column",
            ));
        }
        Ok(out)
    }
    pub(super) fn analyze(&mut self, t: &Table, context: EvaluationContext) -> Result<()> {
        let positions = self.positions(t)?;
        let mut counts = BTreeMap::new();
        let mut bytes = 0;
        for (i, row) in t.rows.iter().enumerate() {
            if i % 1024 == 0 {
                context.check_timeout()?
            }
            let mut key = positions.map(|slot| match row[slot] {
                Value::Integer(v) => Some(Sample::Integer(v)),
                Value::Text(ref s) => Some(Sample::Text(s.clone())),
                _ => None,
            });
            if let Some((_, position, negated)) = &self.field {
                let null = match &row[positions[0]] {
                    Value::Null => true,
                    Value::Record(r) => {
                        r.field(*position)
                            .ok_or_else(|| limit("missing statistics field"))?
                            .1
                            == &Value::Null
                    }
                    _ => return Err(limit("invalid statistics input")),
                };
                key = [Some(Sample::Integer(i64::from(null != *negated))), None];
            } else if self.concat {
                let string = |sample: Option<Sample>| {
                    sample.map(|v| match v {
                        Sample::Integer(n) => n.to_string(),
                        Sample::Text(s) => s,
                    })
                };
                let [left, right] = key.map(string);
                let joined = left.zip(right).map(|(a, b)| Sample::Text(a + &b));
                key = [joined, None];
            }
            bytes = write::budget(bytes, std::mem::size_of::<Key>() + text_bytes(&key))?;
            *counts.entry(key).or_insert(0usize) += 1;
        }
        let mut pairs: Vec<_> = counts.into_iter().collect();
        if self.summary.is_some() {
            self.summary = Some(Summary::collect(&pairs));
        }
        pairs.sort_unstable_by(|(ka, a), (kb, b)| b.cmp(a).then_with(|| ka.cmp(kb)));
        pairs.truncate(TARGET);
        pairs.shrink_to_fit();
        self.common = pairs;
        self.total = t.rows.len();
        Ok(())
    }
}
impl Catalog {
    pub(super) fn validate_statistics(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        for (&id, s) in &self.statistics {
            let invalid = || limit("invalid multivariate statistics");
            let t = self
                .descriptors()
                .find(|(n, _)| self.relation_oids.get(*n) == Some(&s.table))
                .map(|(_, t)| t)
                .ok_or_else(invalid)?;
            let positions = s.positions(t)?;
            if let Some((name, index, _)) = &s.field {
                let Type::Composite(oid) = t.columns[positions[0]].ty else {
                    return Err(invalid());
                };
                if s.concat
                    || s.keys[0] != s.keys[1]
                    || index
                        .checked_sub(1)
                        .and_then(|i| self.enum_types().base.composites.get(&oid)?.get(i))
                        .is_none_or(|(n, _)| n != name)
                {
                    return Err(invalid());
                }
            }
            if id < 16384
                || u64::from(id) >= self.next_relation_oid.unwrap_or_default()
                || self.relation_oids.values().any(|&oid| oid == id)
                || s.name.is_empty()
                || s.name.len() > 63
                || !names.insert(&s.name)
                || (!s.expression() && s.keys[0] >= s.keys[1])
                || (s.expression() && s.summary.is_some())
                || s.summary.as_ref().is_some_and(|v| {
                    v.distinct > s.total
                        || v.distinct < s.common.len()
                        || v.support.iter().any(|&n| n > s.total)
                })
                || s.common.len() > TARGET
                || s.total > MAX_TABLE_ROWS
            {
                return Err(invalid());
            }
            let mut remaining = s.total;
            let mut distinct = BTreeSet::new();
            for (key, n) in &s.common {
                let n = *n;
                if s.expression() && key[1].is_some()
                    || s.field.is_some() && !matches!(key[0], Some(Sample::Integer(0 | 1)))
                {
                    return Err(invalid());
                }
                for (value, slot) in key.iter().zip(positions) {
                    let ty = if s.field.is_some() {
                        Type::Int2
                    } else if s.concat {
                        Type::Text
                    } else {
                        t.columns[slot].ty
                    };
                    if value.as_ref().is_some_and(|value| match value {
                        Sample::Text(s) => {
                            !matches!(ty, Type::Text | Type::Varchar(_)) || s.contains('\0')
                        }
                        Sample::Integer(_) => !matches!(ty, Type::Int2 | Type::Int4 | Type::Int8),
                    }) {
                        return Err(invalid());
                    }
                }
                if n == 0 || n > remaining || !distinct.insert(key) {
                    return Err(invalid());
                }
                remaining -= n;
            }
        }
        Ok(())
    }
    pub(super) fn statistics_ddl(
        &mut self,
        name: RelationName,
        def: Option<(RelationName, Vec<String>, StatisticsKind)>,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "statistics object")?;
        let existing = self
            .statistics
            .iter()
            .find_map(|(&id, s)| (s.name == name.name).then_some(id));
        let Some((table, columns, kind)) = def else {
            let oid = existing.ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("statistics object \"{}\" does not exist", name.name),
                )
            })?;
            if let Some(role) = context.role_oid
                && role != 10
                && role != self.statistics[&oid].owner
            {
                return Err(SqlError::new("42501", "must own statistics object"));
            }
            self.statistics.remove(&oid);
            self.description_catalog.take();
            self.column_catalogs = Default::default();
            return Ok(Output::command("DROP STATISTICS"));
        };
        require_writable_with_path(&table, context.search_path, "table")?;
        let t = table_with_path(self, &table, context.search_path)?;
        if existing.is_some() {
            return Err(SqlError::new(
                "42710",
                format!("statistics object \"{}\" already exists", name.name),
            ));
        }
        if self.statistics.len() >= 1024 {
            return Err(limit("too many statistics objects"));
        }
        let mut columns = columns;
        let field = if let StatisticsKind::FieldNull(name, negated) = &kind {
            let Some(source) = columns.first() else {
                return Err(limit("missing statistics source"));
            };
            let ty = t
                .columns
                .iter()
                .find(|c| c.name == *source)
                .ok_or_else(|| {
                    SqlError::new("42703", format!("column \"{source}\" does not exist"))
                })?
                .ty;
            let Type::Composite(id) = ty else {
                return Err(SqlError::new(
                    "42809",
                    "statistics expression requires a composite column",
                ));
            };
            let index = self
                .enum_types()
                .base
                .composites
                .get(&id)
                .and_then(|fields| fields.iter().position(|(n, _)| n == name))
                .ok_or_else(|| SqlError::new("42703", format!("record has no field \"{name}\"")))?;
            columns.push(source.clone());
            Some((name.clone(), index + 1, *negated))
        } else {
            None
        };
        if columns.len() < 2 {
            return Err(SqlError::new(
                "42P17",
                "extended statistics require at least 2 columns",
            ));
        }
        if columns.len() != 2 || self.partitioned(&table.name) {
            return Err(SqlError::new(
                "0A000",
                "only two-column heap statistics are supported",
            ));
        }
        let mut keys = [0; 2];
        for (slot, col) in keys.iter_mut().zip(columns) {
            let pos = t
                .columns
                .iter()
                .position(|c| c.name == col)
                .ok_or_else(|| {
                    SqlError::new("42703", format!("column \"{col}\" does not exist"))
                })?;
            *slot = t.physical_slot(pos);
        }
        let concat = kind == StatisticsKind::Concat;
        if !concat {
            keys.sort();
        }
        if !concat && field.is_none() && keys[0] == keys[1] {
            return Err(SqlError::new(
                "42701",
                "duplicate column name in statistics definition",
            ));
        }
        let owner = context.role_oid.unwrap_or(10);
        if owner != 10 {
            self.check_relation_owner(owner, &table.name, "table")?
        }
        let s = Entry {
            summary: (kind == StatisticsKind::Default).then(Summary::default),
            concat,
            field,
            comment: None,
            name: name.name,
            table: self.relation_oids[&table.name],
            owner,
            keys,
            total: 0,
            common: vec![],
        };
        s.positions(t)?;
        let oid = self.reserve_relation_oid()?;
        self.statistics.insert(oid, s);
        self.column_catalogs = Default::default();
        self.validate()?;
        Ok(Output::command("CREATE STATISTICS"))
    }

    pub(super) fn copy_statistics(
        &self,
        source: &str,
        table: &Table,
        target: &RelationName,
        comments: bool,
        steps: &mut Vec<Statement>,
    ) -> Result<()> {
        let Some(&oid) = self.relation_oids.get(source) else {
            return Ok(());
        };
        for entry in self.statistics.values().filter(|entry| entry.table == oid) {
            let columns = entry
                .positions(table)?
                .map(|i| table.columns[i].name.clone());
            let key = if entry.expression() {
                "expr".into()
            } else {
                columns.join("_")
            };
            let name = (0..=self.statistics.len() + steps.len())
                .map(|i| {
                    let suffix = if i == 0 {
                        "stat".to_string()
                    } else {
                        format!("stat{i}")
                    };
                    generated_object_name(&target.name, &key, &suffix)
                })
                .find(|name| {
                    !self.statistics.values().any(|s| s.name == *name)
                        && !steps
                            .iter()
                            .any(|step| matches!(step,Statement::Statistics(n,_) if n.name==*name))
                })
                .ok_or_else(|| limit("statistics name search exhausted"))?;
            steps.push(Statement::Statistics(
                RelationName::new(target.schema.clone(), name.clone()),
                Some(Box::new((
                    target.clone(),
                    if entry.field.is_some() {
                        vec![columns[0].clone()]
                    } else {
                        columns.to_vec()
                    },
                    if let Some((name, _, negated)) = &entry.field {
                        StatisticsKind::FieldNull(name.clone(), *negated)
                    } else if entry.concat {
                        StatisticsKind::Concat
                    } else if entry.summary.is_some() {
                        StatisticsKind::Default
                    } else {
                        StatisticsKind::Mcv
                    },
                ))),
            ));
            if comments && let Some(text) = &entry.comment {
                steps.push(Statement::CommentStatistics(
                    RelationName::new(target.schema.clone(), name),
                    Some(text.clone()),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn comment_statistics(
        &mut self,
        name: RelationName,
        text: Option<String>,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "statistics object")?;
        let mut staged = self.clone();
        let entry = staged
            .statistics
            .values_mut()
            .find(|s| s.name == name.name)
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("statistics object \"{}\" does not exist", name.name),
                )
            })?;
        if let Some(role) = context.role_oid
            && role != 10
            && role != entry.owner
        {
            return Err(SqlError::new("42501", "must own statistics object"));
        }
        entry.comment = text;
        staged.description_catalog.take();
        staged.validate()?;
        *self = staged;
        Ok(Output::command("COMMENT"))
    }

    pub(super) fn stats_columns(&self) -> BTreeMap<u32, String> {
        self.statistics
            .iter()
            .filter_map(|(&id, s)| {
                let (_, t) = self
                    .descriptors()
                    .find(|(n, _)| self.relation_oids.get(*n) == Some(&s.table))?;
                let cols = s
                    .positions(t)
                    .ok()?
                    .map(|pos| crate::sql::regclass::quote(&t.columns[pos].name));
                Some((
                    id,
                    if let Some((name, _, negated)) = &s.field {
                        format!(
                            "(({}).{} IS {}NULL)",
                            cols[0],
                            crate::sql::regclass::quote(name),
                            if *negated { "NOT " } else { "" }
                        )
                    } else if s.concat {
                        format!("({} || {})", cols[0], cols[1])
                    } else {
                        cols.join(", ")
                    },
                ))
            })
            .collect()
    }
    pub(super) fn statistics_rows(&self) -> Vec<Vec<Value>> {
        let mut definitions = self.stats_columns();
        self.statistics
            .iter()
            .map(|(&oid, s)| {
                vec![
                    Value::Integer(oid.into()),
                    Value::Integer(s.table.into()),
                    Value::Text(crate::sql::relation::unqualified(&s.name).to_owned()),
                    Value::Integer(scoped::unpack(&s.name).map_or(2200, |(oid, _)| oid.into())),
                    Value::Integer(s.owner.into()),
                    Value::Scalar(
                        crate::sql::discovery::Kind::Int2Vector,
                        if s.expression() {
                            String::new()
                        } else {
                            format!("{} {}", s.keys[0] + 1, s.keys[1] + 1)
                        },
                    ),
                    Value::Null,
                    Value::Array(Box::new(Array {
                        element: Element::Char,
                        dimensions: vec![Dimension {
                            lower: 1,
                            length: if s.summary.is_some() { 3 } else { 1 },
                        }],
                        values: if s.expression() {
                            vec![Value::Byte(b'e')]
                        } else if s.summary.is_some() {
                            vec![Value::Byte(b'd'), Value::Byte(b'f'), Value::Byte(b'm')]
                        } else {
                            vec![Value::Byte(b'm')]
                        },
                    })),
                    if s.expression() {
                        definitions
                            .remove(&oid)
                            .map(Value::Text)
                            .unwrap_or(Value::Null)
                    } else {
                        Value::Null
                    },
                ]
            })
            .collect()
    }
}

#[test]
fn joint_observations_survive_restore() {
    use crate::sql::run;
    let mut c = Catalog::default();
    for sql in [
        "CREATE TABLE pairs(a int,b int)",
        "INSERT INTO pairs VALUES(1,2),(1,2),(1,3),(NULL,1)",
        "CREATE STATISTICS ab (mcv) ON a,b FROM pairs",
        "ANALYZE pairs",
    ] {
        run(sql, &mut c).unwrap();
    }
    let mut c: Catalog = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    let s = c.statistics.values().next().unwrap();
    assert_eq!(s.total, 4);
    assert_eq!(
        s.common[0],
        ([Some(Sample::Integer(1)), Some(Sample::Integer(2))], 2)
    );
    run("ALTER TABLE pairs DROP COLUMN a", &mut c).unwrap();
    assert!(c.statistics.is_empty());
}

#[test]
fn default_dependencies_count_rows_in_consistent_groups() {
    let summary = Summary::collect(&[
        ([Some(Sample::Integer(1)), Some(Sample::Integer(2))], 3),
        ([Some(Sample::Integer(1)), Some(Sample::Integer(3))], 1),
        ([None, Some(Sample::Integer(3))], 2),
    ]);
    assert_eq!(summary.distinct, 3);
    assert_eq!(summary.support, [2, 3]);
}

#[test]
fn field_null_samples_distinguish_present_and_absent_values() {
    use crate::sql::run;
    let mut c = Catalog::default();
    for sql in [
        "CREATE TYPE reading AS (k int, v numeric)",
        "CREATE TABLE samples(a reading)",
        "INSERT INTO samples VALUES ('(1,2)'), ('(1,)'), (NULL)",
        "CREATE STATISTICS present ON ((a).v IS NOT NULL) FROM samples",
        "ANALYZE samples",
    ] {
        run(sql, &mut c).unwrap();
    }
    let c: Catalog = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    c.validate().unwrap();
    let s = c.statistics.values().next().unwrap();
    assert_eq!(s.total, 3);
    assert_eq!(s.common[0], ([Some(Sample::Integer(0)), None], 2));
    assert_eq!(s.common[1], ([Some(Sample::Integer(1)), None], 1));
}
