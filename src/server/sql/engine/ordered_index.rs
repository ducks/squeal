use super::super::parser::{IndexOrder, TextOrder};
use super::*;
use crate::sql::clock_types::INTERVAL;
use std::cmp::Ordering;
use std::sync::{Arc, OnceLock};

pub(super) type Pair = (Option<i32>, Option<i32>);

#[derive(Clone)]
enum Directory {
    Pairs(Box<[Pair]>),
    Integers(Vec<(i64, usize)>),
    // Preserve the stored fields, even when different representations compare equal.
    Intervals(Box<[Option<Box<str>>]>),
}

fn interval_bytes(v: &Value) -> usize {
    std::mem::size_of::<Option<Box<str>>>()
        + match v {
            Value::Scalar(_, text) => text.len(),
            _ => 0,
        }
}

pub(super) struct Build {
    pub(super) dedup: Option<Box<crate::sql::parser::BtreeDedup>>,
    pub(super) name: String,
    pub(super) columns: Vec<usize>,
    pub(super) order: Vec<IndexOrder>,
    pub(super) predicate: Option<String>,
    pub(super) expressions: Vec<String>,
    pub(super) fillfactor: Option<u8>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) dedup: Option<Box<crate::sql::parser::BtreeDedup>>,
    pub(super) name: Box<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fillfactor: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) include: Option<Box<Included>>,
    pub(super) columns: Box<[usize]>,
    // Legacy definitions omit ordering and use ASC NULLS LAST for every key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<Box<[IndexOrder]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) predicate: Option<Box<str>>,
    // Expression slots follow the physical columns in the comparison row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expressions: Option<Box<[String]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) routine: Option<Box<Routine>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) statistics: Option<std::collections::BTreeMap<usize, i16>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) attribute_stats: Vec<attribute_stats::Entry>,
    pub(super) positions: Vec<usize>,
    // One key and starting position per distinct integer. Reconstruct from
    // validated positions on recovery rather than duplicating keys in WAL.
    #[serde(skip)]
    directory: OnceLock<Arc<Directory>>,
    // Table-only write and sort paths do not hold the catalog. Reconstruct
    // the needed row-type descriptors on recovery, just like the directory.
    #[serde(skip)]
    composites: OnceLock<Arc<crate::sql::enums::Registry>>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Routine {
    id: u32,
    definition: crate::sql::routines::Definition,
    null_counts: Option<(usize, usize)>,
}

impl Routine {
    fn capture(
        sql: &str,
        columns: &[Column],
        context: EvaluationContext,
    ) -> Result<Option<Box<Self>>> {
        let expr = crate::sql::parser::stored_expression(sql)?;
        use crate::sql::parser::ExprKind;
        let args = match &expr.kind {
            ExprKind::RoutineCall(_, args) => args,
            ExprKind::Call(name, args)
                if args.is_empty()
                    || context.routines.is_some_and(|r| {
                        r.resolve_signature("public", name, &[Type::Int4]).is_some()
                    }) =>
            {
                args
            }
            _ => return Ok(None),
        };
        if !args.is_empty()
            && !matches!(
                args.as_slice(),
                [crate::sql::parser::Expr {
                    kind: crate::sql::parser::ExprKind::Column(None, _),
                    ..
                }]
            )
        {
            return Err(SqlError::new(
                "0A000",
                "one column required for routine index",
            ));
        }
        let bound = bind::bind_with_context(&expr, columns, context.into())?;
        let Kind::SqlCall(call, _) = bound.kind else {
            if matches!(expr.kind, ExprKind::Call(..)) {
                return Ok(None);
            }
            return Err(limit("invalid index function"));
        };
        let d = context
            .routines
            .and_then(|r| r.definitions.get(&call.oid))
            .ok_or_else(|| limit("missing index routine"))?;
        if !d.sql.as_ref().is_some_and(|sig| {
            sig.volatility == b'i'
                && sig.result == Type::Int4
                && ((sig.plpgsql && !args.is_empty() && sig.types() == [Type::Int4])
                    || (!sig.plpgsql && args.is_empty() && sig.types().is_empty()))
        }) {
            return Err(SqlError::new(
                "42P17",
                "functions in index expression must be marked IMMUTABLE",
            ));
        }
        Ok(Some(Box::new(Self {
            id: call.oid,
            definition: d.clone(),
            null_counts: None,
        })))
    }
    fn predicate_call(sql: &str, context: EvaluationContext) -> Result<Option<(u32, Bound)>> {
        use crate::sql::parser::ExprKind;
        let expr = crate::sql::parser::stored_expression(sql)?;
        if !matches!(&expr.kind, ExprKind::Call(_, args) | ExprKind::RoutineCall(_, args) if args.is_empty())
        {
            return Ok(None);
        }
        let bound = bind::bind_with_context(&expr, &[], context.into())?;
        let Kind::SqlCall(call, _) = &bound.kind else {
            return Ok(None);
        };
        Ok(Some((call.oid, bound)))
    }

    fn registry(&self) -> Result<crate::sql::routines::Registry> {
        let mut registry = crate::sql::routines::Registry::default();
        registry
            .definitions
            .insert(self.id, self.definition.clone());
        registry.validate(&Default::default())?;
        Ok(registry)
    }
    pub(super) fn effect(&self) -> Result<Option<crate::sql::routines::DdlBlock>> {
        crate::sql::parser::function::index_ddl(&self.definition)
    }
    pub(super) fn references(&self, oid: u32) -> bool {
        self.id == oid
    }
    pub(super) fn validate(&self, registry: &crate::sql::routines::Registry) -> Result<()> {
        if registry.definitions.get(&self.id) != Some(&self.definition)
            || self.null_counts.is_some_and(|(rows, nulls)| nulls > rows)
        {
            return Err(limit("index function dependency changed"));
        }
        Ok(())
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Included {
    pub(super) columns: Box<[usize]>,
    // The nth payload belongs to positions[n], regardless of key direction.
    pub(super) payloads: Vec<Vec<Value>>,
}

impl Included {
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + std::mem::size_of_val(&*self.columns)
            + self.payloads.len() * std::mem::size_of::<Vec<Value>>()
            + self
                .payloads
                .iter()
                .flatten()
                .map(Value::bytes)
                .sum::<usize>()
    }

    fn charge(
        &self,
        rows: &[Vec<Value>],
        positions: &[usize],
        offset: usize,
        available: &mut usize,
    ) -> Result<()> {
        for &position in positions {
            let row = &rows[position - offset];
            let bytes = std::mem::size_of::<Vec<Value>>()
                + self.columns.iter().map(|&c| row[c].bytes()).sum::<usize>();
            *available = available
                .checked_sub(bytes)
                .ok_or_else(|| limit("btree INCLUDE payload budget exceeded"))?;
        }
        Ok(())
    }
}

impl Definition {
    fn simple_key(&self) -> bool {
        self.predicate.is_none()
            && self.expressions.is_none()
            && self.order.is_none()
            && self.columns.len() == 1
    }

    fn integer_key(&self, columns: &[Column]) -> bool {
        self.expressions.is_none()
            && self.order.is_none()
            && self.columns.len() == 1
            && matches!(
                columns[self.columns[0]].ty,
                Type::Int2 | Type::Int4 | Type::Int8
            )
    }

    fn pair_key(&self, columns: &[Column]) -> bool {
        self.columns.len() == 2
            && self.expressions.is_none()
            && self.predicate.is_none()
            && self.order.is_none()
            && self
                .columns
                .iter()
                .all(|&i| matches!(columns[i].ty, Type::Int2 | Type::Int4))
    }

    pub(super) fn pairs(&self) -> Option<&[Pair]> {
        match self.directory.get()?.as_ref() {
            Directory::Pairs(keys) => Some(keys),
            _ => None,
        }
    }

    fn index_keys(
        &self,
        rows: &[Vec<Value>],
        columns: &[Column],
        reserved: usize,
    ) -> Arc<Directory> {
        if self.pair_key(columns) {
            let key = |v: &Value| match v {
                Value::Null => None,
                Value::Integer(n) => Some(*n as i32),
                _ => unreachable!("validated integer key"),
            };
            let keys = self
                .positions
                .iter()
                .map(|&pos| {
                    let row = &rows[pos];
                    (key(&row[self.columns[0]]), key(&row[self.columns[1]]))
                })
                .collect();
            return Arc::new(Directory::Pairs(keys));
        }
        let mut groups = Vec::new();
        if self.simple_key() || self.integer_key(columns) {
            let column = self.columns[0];
            if columns[column].ty == INTERVAL {
                let keys = self
                    .positions
                    .iter()
                    .map(|&pos| match &rows[pos][column] {
                        Value::Scalar(_, text) => Some(text.as_str().into()),
                        Value::Null => None,
                        _ => unreachable!("validated interval key"),
                    })
                    .collect();
                return Arc::new(Directory::Intervals(keys));
            }
            let grouped = self
                .dedup
                .as_ref()
                .is_none_or(|d| d.enabled().unwrap_or(false));
            let mut key = None;
            for (slot, &pos) in self.positions.iter().enumerate() {
                let Value::Integer(n) = rows[pos][column] else {
                    return Arc::new(Directory::Integers(Vec::new()));
                };
                if !grouped || key != Some(n) {
                    groups.push((n, slot));
                    key = Some(n);
                }
            }
            groups.shrink_to_fit();
            if groups.len() < reserved {
                groups.reserve_exact(reserved - groups.len());
            }
        }
        Arc::new(Directory::Integers(groups))
    }

    pub(super) fn integer_hits(&self, n: i64) -> Option<usize> {
        let groups = self.groups()?;
        let start = |i: usize| {
            groups
                .get(i)
                .map_or(self.positions.len(), |&(_, offset)| offset)
        };
        Some(
            start(groups.partition_point(|&(x, _)| x <= n))
                - start(groups.partition_point(|&(x, _)| x < n)),
        )
    }

    pub(super) fn groups(&self) -> Option<&[(i64, usize)]> {
        match self.directory.get()?.as_ref() {
            Directory::Integers(g) if !g.is_empty() => Some(g),
            _ => None,
        }
    }

    pub(super) fn intervals(&self) -> Option<&[Option<Box<str>>]> {
        match self.directory.get()?.as_ref() {
            Directory::Intervals(keys) => Some(keys),
            _ => None,
        }
    }

    fn directory_bytes(&self) -> usize {
        match self.directory.get().map(Arc::as_ref) {
            Some(Directory::Pairs(keys)) => std::mem::size_of_val(keys.as_ref()),
            Some(Directory::Integers(g)) => g.capacity() * std::mem::size_of::<(i64, usize)>(),
            Some(Directory::Intervals(keys)) => {
                std::mem::size_of_val(keys.as_ref())
                    + keys.iter().flatten().map(|s| s.len()).sum::<usize>()
            }
            None => 0,
        }
    }

    pub(super) fn allocation(&self) -> usize {
        self.bytes()
            + std::mem::size_of_val(&self.directory)
            + (self.positions.capacity() - self.positions.len()) * std::mem::size_of::<usize>()
    }

    pub(super) fn compact(&mut self) {
        self.positions.shrink_to_fit();
        if let Some(directory) = self.directory.get_mut() {
            if matches!(directory.as_ref(), Directory::Integers(g) if g.capacity()!=g.len()) {
                if let Directory::Integers(g) = Arc::make_mut(directory) {
                    g.shrink_to_fit();
                }
            }
        }
    }

    pub(super) fn attributes(&self, width: usize) -> (usize, Vec<usize>) {
        let mut attributes: Vec<_> = self
            .columns
            .iter()
            .enumerate()
            .map(|(i, &column)| {
                if column >= width || self.order.as_ref().is_some_and(|order| order[i].lower) {
                    0
                } else {
                    column + 1
                }
            })
            .collect();
        if let Some(include) = &self.include {
            attributes.extend(include.columns.iter().map(|column| column + 1));
        }
        (self.columns.len(), attributes)
    }

    pub(super) fn build(spec: Build, table: &Table, context: EvaluationContext) -> Result<Self> {
        let Build {
            dedup,
            name,
            mut columns,
            order,
            predicate,
            expressions,
            fillfactor,
        } = spec;
        let mut routine = None;
        for sql in &expressions {
            if let Some(key) = Routine::capture(sql, &table.columns, context)? {
                if expressions.len() != 1 {
                    return Err(SqlError::new("0A000", "only one routine key is supported"));
                }
                routine = Some(key);
            }
        }
        if expressions.is_empty()
            && let Some(sql) = &predicate
            && let Some((id, call)) = Routine::predicate_call(sql, context)?
        {
            let registry = context
                .routines
                .ok_or_else(|| limit("missing predicate registry"))?;
            let expected = registry.constant_boolean(id)?;
            // Constant predicates can still raise exceptions during construction.
            if bind::evaluate(&call, &[], &[], context)? != Value::Bool(expected) {
                return Err(limit("inconsistent constant predicate"));
            }
            routine = Some(Box::new(Routine {
                id,
                definition: registry.definitions[&id].clone(),
                null_counts: None,
            }));
        }
        let include = (columns.len() > order.len()).then(|| {
            Box::new(Included {
                columns: columns.split_off(order.len()).into(),
                payloads: Vec::new(),
            })
        });
        let mut index = Self {
            dedup,
            name: name.into(),
            fillfactor,
            include,
            columns: columns.into(),
            order: order
                .iter()
                .any(|key| *key != IndexOrder::default())
                .then(|| order.into_boxed_slice()),
            predicate: predicate.map(String::into_boxed_str),
            expressions: (!expressions.is_empty()).then(|| expressions.into_boxed_slice()),
            routine,
            statistics: None,
            attribute_stats: Vec::new(),
            positions: Vec::new(),
            directory: OnceLock::new(),
            composites: OnceLock::new(),
        };
        if let Some(registry) = context.enums {
            index.bind_composites(table, registry)?;
        }
        index.rebuild_with_context(table, context)?;
        Ok(index)
    }

    // Rebuilding an index over the changed attribute would read
    // pre-alteration composite tuples before the column check.
    pub(super) fn check_record_change(
        &self,
        table: &Table,
        registry: &crate::sql::enums::Registry,
        id: u32,
        attr: usize,
    ) -> Result<()> {
        if self.routine.is_none() && self.predicate.is_none() {
            for sql in self.expressions.as_deref().unwrap_or_default() {
                if let Kind::Field(value, position) =
                    index_predicate::key(sql, &table.columns, Some(registry))?.kind
                    && value.ty == Type::Composite(id)
                    && position == attr
                    && let Kind::Column(slot) = value.kind
                    && table
                        .rows
                        .iter()
                        .any(|r| matches!(r[slot], Value::Record(_)))
                {
                    return Err(SqlError::new(
                        "22P07",
                        "row type of datum tuple was altered after the datum's creation",
                    )
                    .hint("See server log for additional details."));
                }
            }
        }
        Ok(())
    }

    pub(super) fn bind_composites(
        &self,
        table: &Table,
        registry: &crate::sql::enums::Registry,
    ) -> Result<()> {
        if self.expressions.is_none() || self.routine.is_some() {
            return Ok(());
        }
        for column in &table.columns {
            let Type::Composite(oid) = column.ty else {
                continue;
            };
            let fields = self.composites.get_or_init(|| {
                let mut snapshot = crate::sql::enums::Registry::default();
                for c in &table.columns {
                    if let Type::Composite(id) = c.ty {
                        if let Some(desc) = registry.base.composites.get(&id) {
                            snapshot.base.composites.insert(id, desc.clone());
                        }
                    }
                }
                Arc::new(snapshot)
            });
            if fields.base.composites.get(&oid) != registry.base.composites.get(&oid) {
                return Err(limit("stale composite index descriptor"));
            }
        }
        Ok(())
    }

    fn expression_type(&self, k: usize, table: &Table, rows: &KeyRows<'_>) -> Option<Type> {
        let slot = *self.columns.get(k)?;
        if slot >= table.columns.len() {
            return rows.types.get(slot - table.columns.len()).copied();
        }
        self.order.as_ref()?.get(k)?.lower.then_some(Type::Text)
    }

    pub(super) fn analyze(&mut self, table: &Table, context: EvaluationContext) -> Result<()> {
        if self.positions.is_empty()
            || (self.expressions.is_none()
                && !self
                    .order
                    .as_ref()
                    .is_some_and(|order| order.iter().any(|o| o.lower)))
        {
            return Ok(());
        }
        let rows = self.keys(table, &[], &self.positions, context)?;
        for (k, &slot) in self.columns.iter().enumerate() {
            let Some(ty) = self.expression_type(k, table, &rows) else {
                continue;
            };
            if self.statistics.as_ref().and_then(|targets| targets.get(&k)) == Some(&0) {
                continue;
            }
            let lower = slot < table.columns.len();
            let mut values = self
                .positions
                .iter()
                .map(|&p| rows.value(p, slot))
                .filter(|v| **v != Value::Null)
                .collect::<Vec<_>>();
            let nulls = self.positions.len() - values.len();
            let width = if ty.size() > 0 {
                ty.size() as usize
            } else {
                values
                    .iter()
                    .map(|v| match v {
                        Value::Text(s) => s.len() + 4,
                        _ => 0,
                    })
                    .sum::<usize>()
                    .checked_div(values.len())
                    .unwrap_or(0)
            };
            let compare = |a: &Value, b: &Value| {
                if lower {
                    if let (Value::Text(a), Value::Text(b)) = (a, b) {
                        let fold = |c: u8| c.to_ascii_lowercase();
                        return a.bytes().map(fold).cmp(b.bytes().map(fold));
                    }
                }
                crate::sql::order::compare(a, b)
            };
            values.sort_unstable_by(|a, b| compare(a, b));
            values.dedup_by(|a, b| compare(a, b).is_eq());
            if let Some(routine) = &mut self.routine {
                routine.null_counts = Some((self.positions.len(), nulls));
            }
            self.attribute_stats
                .retain(|s| s.inherited || s.column != k);
            self.attribute_stats.push(attribute_stats::analyzed_key(
                k,
                self.positions.len(),
                nulls,
                width,
                values.len(),
            ));
        }
        Ok(())
    }
    pub(super) fn rebuild_with_context(
        &mut self,
        table: &Table,
        context: EvaluationContext,
    ) -> Result<()> {
        if !context.restricted
            && let Some(routine) = &self.routine
            && routine.effect()?.is_some()
        {
            return Err(SqlError::new(
                "0A000",
                "writes with index DDL functions are unsupported",
            ));
        }
        self.check_columns(table)?;
        let mut positions = self.matching_rows(&table.columns, &table.rows, 0)?;
        if let Some(include) = &self.include {
            let mut available = MAX_BYTES;
            include.charge(&table.rows, &positions, 0, &mut available)?;
        }
        self.sort(table, &[], &mut positions, context)?;
        if let Some(factor) = self.fillfactor {
            let slots = (positions.len() * 100).div_ceil(usize::from(factor));
            if slots > MAX_BYTES / std::mem::size_of::<usize>() {
                return Err(limit("btree fillfactor allocation exceeds budget"));
            }
            positions.reserve_exact(slots - positions.len());
        }
        self.positions = positions;
        let reserved = self.directory.take().map_or(0, |dir| match dir.as_ref() {
            Directory::Integers(g) => g.capacity(),
            Directory::Intervals(_) | Directory::Pairs(_) => 0,
        });
        self.directory = OnceLock::from(self.index_keys(&table.rows, &table.columns, reserved));
        self.refresh_payloads(&table.rows);
        Ok(())
    }

    pub(super) fn bytes(&self) -> usize {
        // Keep the persisted budget independent of struct padding introduced
        // by optional fields. Charge new options only when present.
        let base = std::mem::size_of_val(&self.name)
            + std::mem::size_of_val(&self.include)
            + std::mem::size_of_val(&self.columns)
            + std::mem::size_of_val(&self.order)
            + std::mem::size_of_val(&self.predicate)
            + std::mem::size_of_val(&self.positions)
            + self
                .dedup
                .as_deref()
                .map_or(0, |d| std::mem::size_of_val(d) + d.value.len())
            + self.fillfactor.map_or(0, |_| std::mem::size_of::<usize>())
            + self.statistics.as_ref().map_or(0, |s| 64 + s.len() * 32)
            + self
                .attribute_stats
                .iter()
                .map(attribute_stats::Entry::bytes)
                .sum::<usize>()
            + self.routine.as_ref().map_or(0, |r| {
                std::mem::size_of::<Routine>()
                    + 4 * (r.definition.body.len()
                        + r.definition.schema.len()
                        + r.definition.name.len())
                    + 256
            });
        self.name.len()
            + self
                .composites
                .get()
                .map_or(0, |r| std::mem::size_of_val(r.as_ref()) + r.base.bytes())
            + self.directory_bytes()
            + self.include.as_deref().map_or(0, Included::bytes)
            + self.order.as_deref().map_or(0, std::mem::size_of_val)
            + self.expressions.as_deref().map_or(0, |sql| {
                std::mem::size_of_val(&self.expressions)
                    + std::mem::size_of_val(sql)
                    + sql.iter().map(String::len).sum::<usize>()
            })
            + self.predicate.as_deref().map_or(0, str::len)
            + (self.columns.len() + self.positions.len()) * std::mem::size_of::<usize>()
            + base
    }

    fn check_columns(&self, table: &Table) -> Result<()> {
        if let Some(config) = &self.dedup {
            config.enabled()?;
        }
        if self.fillfactor.is_some_and(|f| !(10..=100).contains(&f)) {
            return Err(limit("invalid btree fillfactor"));
        }
        if self.name.is_empty()
            || self.name.len() > 63
            || self.name.contains('\0')
            || !(1..=32).contains(&self.columns.len())
            || self
                .order
                .as_ref()
                .is_some_and(|order| order.len() != self.columns.len())
        {
            return Err(limit("invalid btree index definition"));
        }
        if let Some(include) = &self.include {
            if include.columns.is_empty()
                || self.columns.len() + include.columns.len() > 32
                || include.columns.iter().any(|&c| c >= table.columns.len())
            {
                return Err(limit("invalid btree INCLUDE columns"));
            }
        }
        let mut next_slot = table.columns.len();
        for (position, &column) in self.columns.iter().enumerate() {
            if column >= table.columns.len() {
                if column != next_slot
                    || self.order.as_ref().is_some_and(|order| {
                        order[position].lower || order[position].class.is_some()
                    })
                {
                    return Err(limit("invalid btree expression slot"));
                }
                next_slot += 1;
                continue;
            }
            let key = table
                .columns
                .get(column)
                .ok_or_else(|| limit("invalid btree index column"))?;
            if self
                .order
                .as_ref()
                .is_some_and(|order| order[position].lower)
                && !matches!(key.ty, Type::Text | Type::Varchar(_))
            {
                return Err(SqlError::new(
                    "42883",
                    "lower index keys require text or varchar",
                ));
            }
            if self.order.as_ref().is_some_and(|order| {
                order[position].class.is_some()
                    && (order[position].lower
                        || !matches!(
                            key.ty,
                            Type::Text
                                | Type::Varchar(_)
                                | Type::Collated(crate::sql::collation::Locale::C)
                        ))
            }) {
                return Err(limit("invalid btree text class"));
            }
            if !crate::sql::ranges::btree(key.ty)
                && !key.ty.is_mac()
                && key.ty != crate::sql::tid::TYPE
                && !matches!(
                    key.ty,
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Float4
                        | Type::Float8
                        | Type::Bool
                        | Type::Text
                        | Type::Collated(crate::sql::collation::Locale::C)
                        | Type::Name
                        | Type::Oid
                        | Type::Scalar(crate::sql::discovery::Kind::OidVector)
                        | Type::Varchar(_)
                        | INTERVAL
                        | Type::Date
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                        | Type::Uuid
                        | crate::sql::txid::XID8
                        | Type::Inet
                )
            {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported ordinary btree column type",
                ));
            }
        }
        if let Some(stats) = &self.statistics {
            let (keys, attrs) = self.attributes(table.columns.len());
            if stats
                .iter()
                .any(|(&i, v)| i >= keys || attrs[i] != 0 || !(0..=10000).contains(v))
            {
                return Err(limit("invalid index statistics target"));
            }
        }
        let expressions = self.expressions.as_deref();
        if expressions.is_some_and(|sql| sql.is_empty())
            || next_slot - table.columns.len() != expressions.map_or(0, |sql| sql.len())
        {
            return Err(limit("invalid btree expression count"));
        }
        Ok(())
    }

    fn matching_rows(
        &self,
        columns: &[Column],
        rows: &[Vec<Value>],
        offset: usize,
    ) -> Result<Vec<usize>> {
        let Some(sql) = &self.predicate else {
            return Ok((offset..offset + rows.len()).collect());
        };
        if self.expressions.is_none()
            && let Some(routine) = &self.routine
        {
            // Rebind the stored function, but never replay an EXECUTE or other
            // transaction action merely to validate index membership.
            let registry = routine.registry()?;
            let context = EvaluationContext {
                routines: Some(&registry),
                ..Default::default()
            };
            if Routine::predicate_call(sql, context)?.map(|(id, _)| id) != Some(routine.id) {
                return Err(limit("invalid predicate routine dependency"));
            }
            return if registry.constant_boolean(routine.id)? {
                Ok((offset..offset + rows.len()).collect())
            } else {
                Ok(Vec::new())
            };
        }
        let predicate = index_predicate::Predicate::compile(Some(sql), columns)?;
        let mut positions = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if predicate.matches(row)? {
                positions.push(offset + i);
            }
        }
        Ok(positions)
    }

    fn keys<'a>(
        &self,
        table: &'a Table,
        staged: &'a [Vec<Value>],
        positions: &[usize],
        context: EvaluationContext,
    ) -> Result<KeyRows<'a>> {
        let mut rows = KeyRows {
            existing: &table.rows,
            staged,
            projected: Vec::new(),
            types: Vec::new(),
        };
        let Some(expressions) = &self.expressions else {
            return Ok(rows);
        };
        let registry = self.routine.as_deref().map(Routine::registry).transpose()?;
        let context = EvaluationContext {
            routines: registry.as_ref(),
            ..context.maintenance()
        };
        let keys = expressions
            .iter()
            .map(|sql| {
                if self.routine.is_some() {
                    let recovered = Routine::capture(sql, &table.columns, context)?;
                    if recovered.as_ref().map(|r| r.id) != self.routine.as_ref().map(|r| r.id) {
                        return Err(limit("invalid stored index routine"));
                    }
                    let key = bind::bind_with_context(
                        &crate::sql::parser::stored_expression(sql)?,
                        &table.columns,
                        context.into(),
                    )?;
                    // The only supported PERFORM wrapper returns its sole
                    // argument. Validation and recovery must never issue
                    // SQL. Writes run separately on a staged catalog.
                    if let Some(routine) = &self.routine
                        && routine.effect()?.is_some()
                    {
                        if !staged.is_empty() {
                            return Err(SqlError::new(
                                "0A000",
                                "writes with index DDL functions are unsupported",
                            ));
                        }
                        let Kind::SqlCall(_, mut args) = key.kind else {
                            return Err(limit("invalid stored PERFORM wrapper"));
                        };
                        return args
                            .pop()
                            .ok_or_else(|| limit("missing index function argument"));
                    }
                    Ok(key)
                } else {
                    index_predicate::key(
                        sql,
                        &table.columns,
                        self.composites.get().map(Arc::as_ref),
                    )
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let count = table.rows.len() + staged.len();
        let mut available = MAX_BYTES
            .checked_sub(count * std::mem::size_of::<Vec<Value>>())
            .ok_or_else(|| limit("btree projection budget exceeded"))?;
        rows.types = keys.iter().map(|key| key.ty).collect();
        rows.projected.resize_with(count, Vec::new);
        for &position in positions {
            for key in &keys {
                let value = bind::evaluate(key, rows.row(position), &[], context)?;
                available = available
                    .checked_sub(value.bytes())
                    .ok_or_else(|| limit("btree projection budget exceeded"))?;
                rows.projected[position].push(value);
            }
        }
        Ok(rows)
    }

    // A sequential CLUSTER feeds heap tuples into the key sort in
    // physical order. There is no index TID tie breaker in that sort.
    pub(super) fn cluster_positions(
        &mut self,
        table: &Table,
        context: EvaluationContext,
    ) -> Result<()> {
        if context.scans.indexscan {
            return self.rebuild_with_context(table, context);
        }
        let mut positions: Vec<_> = (0..table.rows.len()).collect();
        let rows = self.keys(table, &[], &positions, context)?;
        crate::sql::order::partition_sort(&mut positions, |&a, &b| {
            compare_keys(
                &self.columns,
                self.order.as_deref().unwrap_or_default(),
                &rows,
                a,
                b,
            )
        });
        self.positions = positions;
        Ok(())
    }

    fn sort(
        &self,
        table: &Table,
        staged: &[Vec<Value>],
        positions: &mut [usize],
        context: EvaluationContext,
    ) -> Result<()> {
        let rows = self.keys(table, staged, positions, context)?;
        positions.sort_unstable_by(|&a, &b| {
            compare(
                &self.columns,
                self.order.as_deref().unwrap_or_default(),
                &rows,
                a,
                b,
            )
        });
        Ok(())
    }

    fn refresh_payloads(&mut self, rows: &[Vec<Value>]) {
        if let Some(include) = &mut self.include {
            include.payloads.clear();
            include
                .payloads
                .extend(self.positions.iter().map(|&position| {
                    include
                        .columns
                        .iter()
                        .map(|&c| rows[position][c].clone())
                        .collect()
                }));
        }
    }

    // A delta carries the full index but only the new rows. Check the
    // references before projecting onto the rows available for shape validation.
    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        self.directory.take();
        let total = previous + appended;
        anyhow::ensure!(
            self.positions.len() <= total
                && (self.predicate.is_some() || self.positions.len() == total),
            "invalid delta index length"
        );
        let mut seen = vec![false; total];
        for &position in &self.positions {
            anyhow::ensure!(
                position < total && !seen[position],
                "invalid delta index position"
            );
            seen[position] = true;
        }
        if let Some(include) = &mut self.include {
            anyhow::ensure!(
                include.payloads.len() == self.positions.len()
                    && include
                        .payloads
                        .iter()
                        .all(|values| values.len() == include.columns.len()),
                "invalid delta INCLUDE length"
            );
            let mut positions = self.positions.iter();
            include.payloads.retain(|_| {
                let position = positions.next().expect("equal payload and position counts");
                *position >= previous
            });
        }
        self.positions.retain_mut(|position| {
            if *position < previous {
                return false;
            }
            *position -= previous;
            true
        });
        Ok(())
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_columns(table)?;
        let rows = &table.rows;
        if self.positions.len() > rows.len()
            || rows.iter().any(|row| row.len() != table.columns.len())
            || self.positions.iter().any(|&i| i >= rows.len())
            || self.columns.iter().any(|&c| {
                table.columns.get(c).is_some_and(|col| {
                    matches!(col.ty, Type::Inet | INTERVAL)
                        && rows.iter().any(|row| !stored_value_valid(&row[c], col.ty))
                })
            })
        {
            return Err(limit("invalid btree index positions"));
        }
        let keys = self.keys(table, &[], &self.positions, EvaluationContext::default())?;
        if !attribute_stats::valid_entries(&self.attribute_stats, |k| {
            self.expression_type(k, table, &keys)
        }) {
            return Err(limit("invalid expression index statistics"));
        }
        if self.positions.windows(2).any(|pair| {
            !compare(
                &self.columns,
                self.order.as_deref().unwrap_or_default(),
                &keys,
                pair[0],
                pair[1],
            )
            .is_lt()
        }) {
            return Err(limit("invalid btree index positions"));
        }
        if let Some(include) = &self.include {
            if include.payloads.len() != self.positions.len() {
                return Err(limit("invalid btree INCLUDE length"));
            }
            for (&position, payload) in self.positions.iter().zip(&include.payloads) {
                if payload.len() != include.columns.len()
                    || payload.iter().zip(&include.columns).any(|(value, &c)| {
                        !stored_value_valid(value, table.columns[c].ty)
                            || !stored_value_valid(&rows[position][c], table.columns[c].ty)
                            || !delta::stored_equal(value, &rows[position][c])
                    })
                {
                    return Err(limit("invalid btree INCLUDE payload"));
                }
            }
        }
        // Strict order rules out duplicates. Verify membership separately
        // because a partial index can omit any number of rows.
        if self.predicate.is_some() {
            let expected = self.matching_rows(&table.columns, rows, 0)?;
            let mut actual = self.positions.clone();
            actual.sort_unstable();
            if expected != actual {
                return Err(limit("invalid partial index membership"));
            }
        } else if self.positions.len() != rows.len() {
            return Err(limit("incomplete btree index"));
        }
        self.directory
            .get_or_init(|| self.index_keys(&table.rows, &table.columns, 0));
        Ok(())
    }
}

pub(super) fn stage(
    table: &Table,
    rows: &[Vec<Value>],
    available: &mut usize,
) -> Result<Vec<Vec<usize>>> {
    table
        .ordered_indexes
        .iter()
        .map(|index| {
            let positions = index.matching_rows(&table.columns, rows, table.rows.len())?;
            if index.simple_key() && table.columns[index.columns[0]].ty == INTERVAL {
                for &pos in &positions {
                    let bytes = interval_bytes(&rows[pos - table.rows.len()][index.columns[0]]);
                    *available = available
                        .checked_sub(bytes)
                        .ok_or_else(|| limit("btree key directory budget exceeded"))?;
                }
            }
            if index.pair_key(&table.columns) {
                *available = available
                    .checked_sub(positions.len() * std::mem::size_of::<Pair>())
                    .ok_or_else(|| limit("btree key directory budget exceeded"))?;
            }
            if index.integer_key(&table.columns) {
                // Each incoming row can add at most one distinct key.
                *available = available
                    .checked_sub(positions.len() * std::mem::size_of::<(i64, usize)>())
                    .ok_or_else(|| limit("btree key directory budget exceeded"))?;
            }
            *available = available
                .checked_sub(std::mem::size_of_val(positions.as_slice()))
                .ok_or_else(|| limit("btree position budget exceeded"))?;
            if let Some(include) = &index.include {
                include.charge(rows, &positions, table.rows.len(), available)?;
            }
            let mut combined = index.positions.clone();
            combined.extend(positions);
            index.sort(table, rows, &mut combined, EvaluationContext::default())?;
            Ok(combined)
        })
        .collect()
}

pub(super) fn publish(table: &mut Table, additions: Vec<Vec<usize>>) {
    for (index, positions) in table.ordered_indexes.iter_mut().zip(additions) {
        index.positions = positions;
        index.directory = OnceLock::from(index.index_keys(&table.rows, &table.columns, 0));
        index.refresh_payloads(&table.rows);
    }
}

struct KeyRows<'a> {
    existing: &'a [Vec<Value>],
    staged: &'a [Vec<Value>],
    projected: Vec<Vec<Value>>,
    types: Vec<Type>,
}

impl KeyRows<'_> {
    fn row(&self, position: usize) -> &[Value] {
        self.existing
            .get(position)
            .unwrap_or_else(|| &self.staged[position - self.existing.len()])
    }

    fn value(&self, position: usize, column: usize) -> &Value {
        let row = self.row(position);
        row.get(column)
            .unwrap_or_else(|| &self.projected[position][column - row.len()])
    }
}

fn compare(
    columns: &[usize],
    ordering: &[IndexOrder],
    rows: &KeyRows<'_>,
    a: usize,
    b: usize,
) -> Ordering {
    compare_keys(columns, ordering, rows, a, b).then_with(|| a.cmp(&b))
}

fn compare_keys(
    columns: &[usize],
    ordering: &[IndexOrder],
    rows: &KeyRows<'_>,
    a: usize,
    b: usize,
) -> Ordering {
    for (key, &column) in columns.iter().enumerate() {
        let options = ordering.get(key).copied().unwrap_or_default();
        let (left, right) = (rows.value(a, column), rows.value(b, column));
        let order = match (left, right) {
            (Value::Null, Value::Null) => Ordering::Equal,
            (Value::Null, _) if options.nulls_first => Ordering::Less,
            (Value::Null, _) => Ordering::Greater,
            (_, Value::Null) if options.nulls_first => Ordering::Greater,
            (_, Value::Null) => Ordering::Less,
            (Value::Text(a), Value::Text(b)) if options.class == Some(TextOrder::Bpchar) => {
                let order = a.trim_end_matches(' ').cmp(b.trim_end_matches(' '));
                if options.descending {
                    order.reverse()
                } else {
                    order
                }
            }
            (Value::Text(a), Value::Text(b)) if options.lower => {
                // In the C locale lower() folds ASCII only. Compare without allocating folded rows.
                let fold = |byte: u8| byte.to_ascii_lowercase();
                let order = a.bytes().map(fold).cmp(b.bytes().map(fold));
                if options.descending {
                    order.reverse()
                } else {
                    order
                }
            }
            _ if options.descending => crate::sql::order::compare(right, left),
            _ => crate::sql::order::compare(left, right),
        };
        if !order.is_eq() {
            return order;
        }
    }
    Ordering::Equal
}

#[test]
fn ordinary_keys_keep_duplicates_and_nulls_in_order() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (a bool, b int)", &mut catalog).unwrap();
    run(
        "INSERT INTO items VALUES (true,1),(false,NULL),(false,-1),(NULL,0)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON items USING btree (a,b)", &mut catalog).unwrap();
    run(
        "INSERT INTO items VALUES (false,-1),(false,3)",
        &mut catalog,
    )
    .unwrap();
    let mut stored: Catalog =
        serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    stored.validate().unwrap();
    let index = &stored.tables["items"].ordered_indexes[0];
    assert_eq!(index.positions, [2, 4, 5, 1, 0, 3]);
    for bad in [
        vec![2, 4, 5, 1, 0],
        vec![2, 2, 5, 1, 0, 3],
        vec![2, 4, 5, 1, 0, 6],
        vec![4, 2, 5, 1, 0, 3],
    ] {
        stored.tables.get_mut("items").unwrap().ordered_indexes[0].positions = bad;
        assert!(stored.validate().is_err());
    }
    run("DROP TABLE items", &mut catalog).unwrap();
    assert!(!catalog.relation_oids.contains_key("items_a_b_idx"));
}

#[test]
fn partial_keys_include_only_true_rows_and_keep_key_order() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE requests (id int, status int, tokens int, feature varchar(20), created timestamp)", &mut catalog).unwrap();
    run("INSERT INTO requests VALUES (3,500,NULL,'z','2026-01-01'),(1,200,1,NULL,NULL),(4,NULL,NULL,'a','2025-01-01')", &mut catalog).unwrap();
    run("CREATE INDEX failed ON requests (id) WHERE status < 200 OR status > 299 OR (status IS NULL AND COALESCE(tokens,0) <= 0)", &mut catalog).unwrap();
    run(
        "CREATE INDEX selected ON requests (feature,id) WHERE status = ANY (ARRAY[500,503])",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE INDEX dated ON requests (created) WHERE created IS NOT NULL",
        &mut catalog,
    )
    .unwrap();
    run(
        "INSERT INTO requests VALUES (2,503,0,'b',NULL),(5,NULL,1,'z',NULL)",
        &mut catalog,
    )
    .unwrap();
    let indexes = &catalog.tables["requests"].ordered_indexes;
    assert_eq!(indexes[0].positions, [3, 0, 2]);
    assert_eq!(indexes[1].positions, [3, 0]);
    assert_eq!(indexes[2].positions, [2, 0]);
    catalog.validate().unwrap();
}

#[test]
fn partial_predicate_errors_preserve_rows_and_indexes() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE events (id int, tags int[])", &mut catalog).unwrap();
    run("CREATE INDEX ON events USING gin (tags)", &mut catalog).unwrap();
    run("CREATE INDEX ON events (id)", &mut catalog).unwrap();
    run(
        "CREATE INDEX neg ON events (id) WHERE -id > 0",
        &mut catalog,
    )
    .unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for sql in [
        "CREATE INDEX ON events (id) WHERE CURRENT_TIMESTAMP IS NULL",
        "CREATE INDEX ON events (id) WHERE $1",
        "CREATE UNIQUE INDEX ON events (id) WHERE CURRENT_TIMESTAMP IS NULL",
        "CREATE INDEX ON events USING gin (tags) WHERE id > 0",
        "INSERT INTO events VALUES (-1,'{4}'),('-2147483648','{5}')",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn partial_position_budget_only_charges_matching_rows() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (a int)", &mut catalog).unwrap();
    run("CREATE INDEX ON items (a) WHERE a > 0", &mut catalog).unwrap();
    run("CREATE INDEX ON items (a) WHERE a < 0", &mut catalog).unwrap();
    let table = &catalog.tables["items"];
    let rows = vec![
        vec![Value::Integer(-1)],
        vec![Value::Null],
        vec![Value::Integer(0)],
        vec![Value::Integer(1)],
    ];
    // Each matching integer key retains a position and reserves one group.
    let bytes = 2 * (std::mem::size_of::<usize>() + std::mem::size_of::<(i64, usize)>());
    let mut available = 0;
    assert_eq!(
        stage(table, &rows[1..3], &mut available).unwrap(),
        [Vec::<usize>::new(), Vec::new()]
    );
    let mut available = bytes - 1;
    assert_eq!(
        stage(table, &rows, &mut available).unwrap_err().code,
        "54000"
    );
    let mut available = bytes;
    assert_eq!(
        stage(table, &rows, &mut available).unwrap(),
        [vec![3], vec![0]]
    );
    assert_eq!(available, 0);
}

#[test]
fn legacy_order_retains_encoding_and_memory_charge() {
    let legacy = r#"{"name":"ix","columns":[0],"positions":[0,1]}"#;
    let definition: Definition = serde_json::from_str(legacy).unwrap();
    assert_eq!(serde_json::to_string(&definition).unwrap(), legacy);
    let previous = std::mem::size_of::<String>()
        + std::mem::size_of::<Option<String>>()
        + 2 * std::mem::size_of::<Vec<usize>>();
    assert_eq!(
        definition.bytes(),
        previous + 2 + 3 * std::mem::size_of::<usize>()
    );
}

#[test]
fn invalid_order_does_not_publish_an_index() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (id int, tags int[])", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for sql in [
        "CREATE INDEX ON items (id DESC ASC)",
        "CREATE INDEX ON items (id NULLS)",
        "CREATE INDEX ON items (id NULLS LAST DESC)",
        "CREATE INDEX ON items (id ASC NULLS FIRST NULLS LAST)",
        "CREATE INDEX ON items USING gin (tags DESC)",
        "CREATE UNIQUE INDEX ON items (id DESC ASC)",
        "CREATE UNIQUE INDEX ON items (id DESC NULLS LAST NULLS FIRST)",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
    run("CREATE UNIQUE INDEX ON items (id DESC)", &mut catalog).unwrap();
    run("INSERT INTO items(id) VALUES (7)", &mut catalog).unwrap();
    let duplicate = run("INSERT INTO items(id) VALUES (7)", &mut catalog)
        .err()
        .unwrap();
    assert_eq!(duplicate.code, "23505");
    catalog.validate().unwrap();
}

#[test]
fn included_values_follow_positions_and_do_not_sort_ties() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE visits (id int, label text, keep boolean)",
        &mut catalog,
    )
    .unwrap();
    run(
        "INSERT INTO visits VALUES (1,'z',true),(9,'excluded',false),(1,'a',true)",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE INDEX ON visits (id DESC) INCLUDE (label,id,label) WHERE keep",
        &mut catalog,
    )
    .unwrap();
    run(
        "INSERT INTO visits VALUES (2,NULL,true),(3,'unknown',NULL)",
        &mut catalog,
    )
    .unwrap();
    catalog.validate().unwrap();
    let index = &catalog.tables["visits"].ordered_indexes[0];
    assert_eq!(index.positions, [3, 0, 2]);
    let include = index.include.as_ref().unwrap();
    assert_eq!(&*include.columns, &[1, 0, 1]);
    assert_eq!(
        include.payloads,
        [
            vec![Value::Null, Value::Integer(2), Value::Null],
            vec![
                Value::Text("z".into()),
                Value::Integer(1),
                Value::Text("z".into())
            ],
            vec![
                Value::Text("a".into()),
                Value::Integer(1),
                Value::Text("a".into())
            ]
        ]
    );
}

#[test]
fn included_bytes_are_charged_only_for_matching_rows() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE visits (id int, label text)", &mut catalog).unwrap();
    run(
        "CREATE INDEX ON visits (id) INCLUDE (label) WHERE id > 0",
        &mut catalog,
    )
    .unwrap();
    let table = &catalog.tables["visits"];
    let rows = vec![
        vec![Value::Integer(1), Value::Text("one".into())],
        vec![Value::Integer(0), Value::Text("unused".into())],
    ];
    let bytes = std::mem::size_of::<usize>()
        + std::mem::size_of::<(i64, usize)>()
        + std::mem::size_of::<Vec<Value>>()
        + rows[0][1].bytes();
    let mut short = bytes - 1;
    assert_eq!(stage(table, &rows, &mut short).unwrap_err().code, "54000");
    let mut exact = bytes;
    assert_eq!(stage(table, &rows, &mut exact).unwrap(), [vec![0]]);
    assert_eq!(exact, 0);
}

#[test]
fn malformed_inet_key_cannot_reach_network_comparison() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE nets (address inet)", &mut catalog).unwrap();
    run(
        "INSERT INTO nets VALUES ('10.0.0.1'),('10.0.0.2')",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON nets (address)", &mut catalog).unwrap();
    let mut json = serde_json::to_value(&catalog).unwrap();
    for row in json["tables"]["nets"]["rows"].as_array_mut().unwrap() {
        row[0]["Inet"]["bits"] = 255.into();
    }
    assert!(
        serde_json::from_value::<Catalog>(json)
            .unwrap()
            .validate()
            .is_err()
    );
}

#[test]
fn date_keys_validate_sentinel_order() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE days (d date)", &mut catalog).unwrap();
    run(
        "INSERT INTO days VALUES ('infinity'),(NULL),('0001-01-01 BC')",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON days (d DESC NULLS LAST)", &mut catalog).unwrap();
    run(
        "INSERT INTO days VALUES ('-infinity'),('2000-01-01')",
        &mut catalog,
    )
    .unwrap();
    catalog.validate().unwrap();
    let positions = &mut catalog.tables.get_mut("days").unwrap().ordered_indexes[0].positions;
    assert_eq!(*positions, [0, 4, 2, 3, 1]);
    positions.swap(2, 3);
    assert!(catalog.validate().is_err());
}

#[test]
fn lower_key_budget_counts_metadata_and_matching_positions() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE labels (name text, keep bool)", &mut catalog).unwrap();
    run(
        "CREATE INDEX ON labels (lower(name)) WHERE keep",
        &mut catalog,
    )
    .unwrap();
    let table = &catalog.tables["labels"];
    let index = &table.ordered_indexes[0];
    let mut plain = index.clone();
    plain.order = None;
    assert_eq!(
        index.bytes(),
        plain.bytes() + std::mem::size_of::<IndexOrder>()
    );
    let rows = vec![
        vec![Value::Text("ABC".into()), Value::Bool(true)],
        vec![Value::Text("xyz".into()), Value::Bool(false)],
    ];
    let mut available = std::mem::size_of::<usize>() - 1;
    assert_eq!(
        stage(table, &rows, &mut available).unwrap_err().code,
        "54000"
    );
    let mut available = std::mem::size_of::<usize>();
    assert_eq!(stage(table, &rows, &mut available).unwrap(), [vec![0]]);
    assert_eq!(available, 0);
}

#[test]
fn lower_keys_reject_unsupported_expressions_before_publication() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE labels (id int, name text)", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for key in [
        "lower(id::text)",
        "lower(lower(name))",
        "lower(name::varchar(1))",
        "lower('x')",
        "lower($1)",
        "md5(name)",
    ] {
        let sql = format!("CREATE INDEX invalid ON labels ({key})");
        assert!(run(&sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn expression_keys_bind_before_rows_and_fail_before_publication() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE events (data text, active bool)", &mut catalog).unwrap();
    run("CREATE INDEX ON events (active)", &mut catalog).unwrap();
    let empty = serde_json::to_vec(&catalog).unwrap();
    for key in [
        "CURRENT_TIMESTAMP IS NULL",
        "missing IS NOT NULL",
        "data::jsonb ->> data",
        "data::jsonb ->> $1",
    ] {
        let create = format!("CREATE INDEX bad ON events (({key}))");
        assert!(run(&create, &mut catalog).is_err(), "{create}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), empty);
    }
    run(
        "CREATE INDEX ON events ((data::jsonb ->> 'key')) WHERE active",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO events VALUES ('bad',false)", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    let error = run(
        "INSERT INTO events VALUES ('{}',true),('bad',true)",
        &mut catalog,
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "22P02");
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
}

#[test]
fn grouping_option_retains_search_positions() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE entries(a integer)", &mut catalog).unwrap();
    run("INSERT INTO entries VALUES(2),(1),(2),(3)", &mut catalog).unwrap();
    run(
        "CREATE INDEX grouped ON entries(a) WITH (deduplicate_items=on)",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE INDEX separate ON entries(a) WITH (deduplicate_items=off)",
        &mut catalog,
    )
    .unwrap();
    let indexes = &catalog.tables["entries"].ordered_indexes;
    assert_eq!(indexes[0].positions, indexes[1].positions);
    assert_eq!(indexes[0].groups().unwrap(), &[(1, 0), (2, 1), (3, 3)]);
    assert_eq!(
        indexes[1].groups().unwrap(),
        &[(1, 0), (2, 1), (2, 2), (3, 3)]
    );
}
