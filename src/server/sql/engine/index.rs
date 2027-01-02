use super::*;

pub(super) const MAX_INDEXES: usize = 1024;

impl Catalog {
    pub(in crate::sql) fn invalid_unique_count(&self) -> usize {
        self.tables
            .values()
            .flat_map(|t| &t.unique_indexes)
            .filter(|i| i.invalid)
            .count()
    }

    pub(super) fn rebuild_single_index(
        &mut self,
        name: &RelationName,
        context: EvaluationContext,
    ) -> Result<()> {
        let identity = self.relation_identity(name)?;
        if identity.kind != relation_identity::RelationKind::Index {
            return Err(SqlError::new(
                "42809",
                format!(r#""{name}" is not an index"#),
            ));
        }
        if let Some(actor) = context.role_oid {
            self.check_relation_owner(actor, &name.name, "index")?;
        }
        if self.tables.values().any(|t| t.exclusion_index(&name.name)) {
            return Err(SqlError::new(
                "0A000",
                "concurrent index creation for exclusion constraints is not supported",
            ));
        }
        // Unique keys are derived from stored rows. Rebuild and validate them
        // before publishing the replacement identity.
        for table in self.tables.values_mut() {
            if let Some(primary) = table
                .primary_key
                .as_ref()
                .filter(|primary| primary.name == name.name)
            {
                let mut keys = primary_key::Keys::primary(primary, table)?;
                for row in table.rows.iter() {
                    keys.insert(row)?;
                }
                self.replace_index_identity(&name.name)?;
                return self.validate();
            }
            if let Some(pos) = table
                .unique_indexes
                .iter()
                .position(|idx| idx.name == name.name)
            {
                let mut replacement = table.unique_indexes[pos].clone();
                replacement.invalid = false;
                if let Err(error) = replacement.keys(table) {
                    if error.code != "23505" || !table.unique_indexes[pos].invalid {
                        return Err(build_error(error, &replacement.name));
                    }
                    let base = &replacement.name;
                    let mut suffix = "_ccnew".to_owned();
                    let mut n = 0usize;
                    let failed = loop {
                        let key = format!("{}{suffix}", clip_identifier(base, 63 - suffix.len()));
                        if !self.relation_oids.contains_key(&key) {
                            break key;
                        }
                        n += 1;
                        suffix = format!("_ccnew{n}");
                    };
                    replacement.name = failed.clone();
                    replacement.invalid = true;
                    replacement.constraint = None;
                    table.unique_indexes.push(replacement);
                    let oid = self.reserve_relation_oid()?;
                    self.relation_oids.insert(failed.clone(), oid);
                    self.validate()?;
                    return Err(build_error(error, &failed));
                }
                table.unique_indexes[pos] = replacement;
                self.replace_index_identity(&name.name)?;
                return self.validate();
            }
        }
        // Keep all unrelated indexes intact, including BRIN summary state.
        if let Some((owner, pos, mut replacement)) =
            self.tables.iter().find_map(|(owner, table)| {
                let pos = table
                    .ordered_indexes
                    .iter()
                    .position(|idx| idx.name.as_ref() == name.name.as_str())?;
                Some((owner.clone(), pos, table.ordered_indexes[pos].clone()))
            })
        {
            replacement.rebuild_with_context(&self.tables[&owner], context.maintenance())?;
            self.replace_index_identity(&name.name)?;
            self.tables.get_mut(&owner).unwrap().ordered_indexes[pos] = replacement;
            return self.validate();
        }
        let (owner, pos, index) = self
            .tables
            .iter()
            .find_map(|(owner, table)| {
                let pos = table
                    .brin_indexes
                    .iter()
                    .position(|idx| idx.name == name.name)?;
                let idx = &table.brin_indexes[pos];
                Some((owner.clone(), pos, idx.rebuilt(table)))
            })
            .ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "concurrent single-index rebuild requires a supported BRIN or B-tree index",
                )
            })?;
        let index = index?;
        self.replace_index_identity(&name.name)?;
        self.tables.get_mut(&owner).unwrap().brin_indexes[pos] = index;
        self.validate()
    }

    pub(in super::super) fn relation_name_in_use(&self, name: &str) -> bool {
        self.relation_oids.contains_key(name)
    }
    pub(in super::super) fn index_name(
        &self,
        table: &RelationName,
        requested: Option<&str>,
        columns: &[String],
        kind: &IndexKind,
    ) -> Result<String> {
        if let Some(name) = requested {
            return Ok(name.into());
        }
        let mut used = BTreeSet::new();
        let mut addition = String::new();
        for (position, column) in columns.iter().enumerate() {
            let column = match kind {
                IndexKind::Ordinary { order, .. }
                    if order.get(position).is_some_and(|key| key.lower) =>
                {
                    "lower"
                }
                IndexKind::Unique { numeric_keys, .. }
                    if numeric_keys.contains(&(position, crate::sql::parser::NumericKey::Abs)) =>
                {
                    "abs"
                }
                IndexKind::Unique { numeric_keys, .. }
                    if numeric_keys.iter().any(|(key, _)| *key == position) =>
                {
                    "expr"
                }
                IndexKind::Unique { concat_keys, .. }
                    if concat_keys.iter().any(|(key, _, _)| *key == position) =>
                {
                    if concat_keys.iter().any(|(key, _, form)| {
                        *key == position && *form == crate::sql::parser::ConcatForm::Function
                    }) {
                        "textcat"
                    } else {
                        "expr"
                    }
                }
                IndexKind::Unique { coalesce_keys, .. }
                    if coalesce_keys.iter().any(|(key, _)| *key == position) =>
                {
                    "coalesce"
                }
                IndexKind::Unique { lower_keys, .. } if lower_keys.contains(&position) => "lower",
                IndexKind::Unique { upper_keys, .. } if upper_keys.contains(&position) => "upper",
                IndexKind::Unique { md5_keys, .. } if md5_keys.contains(&position) => "md5",
                _ => column.as_str(),
            };
            let mut chosen = column.to_owned();
            for suffix in 1..=used.len() + 1 {
                if !used.contains(&chosen) {
                    break;
                }
                let suffix = suffix.to_string();
                chosen = format!("{}{}", clip_identifier(column, 63 - suffix.len()), suffix);
            }
            used.insert(chosen.clone());
            if !addition.is_empty() {
                addition.push('_');
            }
            addition.push_str(&chosen);
            if addition.len() >= 64 {
                break;
            }
        }
        for attempt in 0..=self.relation_oids.len() {
            let label = if attempt == 0 {
                "idx".into()
            } else {
                format!("idx{attempt}")
            };
            let name = generated_object_name(&table.name, &addition, &label);
            if !self.relation_oids.contains_key(&name) {
                return Ok(name);
            }
        }
        Err(limit("index name search exhausted"))
    }
}

pub(super) fn create(
    catalog: &mut Catalog,
    name: Option<String>,
    relation: RelationName,
    columns: Vec<String>,
    kind: IndexKind,
    context: EvaluationContext,
) -> Result<Output> {
    if let IndexKind::Unique { only, include, .. } = &kind {
        if catalog.partitioned(&relation.name) {
            let name = &relation.name;
            let keys = &columns[..columns.len() - include];
            if catalog.partitions.range_offsets.contains_key(name)
                || catalog.partitions.divisors.contains_key(name)
                || catalog.partitions.text_keys.get(name) == Some(&true)
                || catalog.range_keys[name].iter().any(|k| !keys.contains(k))
            {
                return Err(SqlError::new(
                    "0A000",
                    "unique constraint on partitioned table must include all partitioning columns",
                ));
            }
            if !only && catalog.has_children(name) {
                return Err(SqlError::new(
                    "0A000",
                    "recursive unique index creation is unsupported",
                ));
            }
        }
    }
    if let IndexKind::Ordinary {
        only: false,
        predicate,
        expressions,
        order,
        ..
    } = &kind
    {
        if catalog.partitioned(&relation.name) && catalog.has_children(&relation.name) {
            if predicate.is_some()
                || !expressions.is_empty()
                || order.len() != columns.len()
                || order.iter().any(|o| o.lower)
            {
                return Err(SqlError::new(
                    "0A000",
                    "recursive indexes require simple column keys",
                ));
            }
            let root = catalog.index_name(&relation, name.as_deref(), &columns, &kind)?;
            let mut staged = catalog.clone();
            create_one(
                &mut staged,
                Some(root.clone()),
                relation.clone(),
                columns.clone(),
                kind.clone(),
                context,
                false,
            )?;
            let mut parents = BTreeMap::from([(relation.name.clone(), root)]);
            // Descendants are in parent-first order. Install links only in the
            // staged catalog, so any failed build rolls back the whole tree.
            for child in catalog.descendants(&relation.name) {
                let Some((parent, ..)) = catalog.partitions.children.get(child) else {
                    continue;
                };
                let base = parents
                    .get(parent)
                    .ok_or_else(|| limit("missing partition index parent"))?;
                let parent_index = staged.tables[parent]
                    .ordered_indexes
                    .iter()
                    .find(|i| i.name.as_ref() == base)
                    .ok_or_else(|| limit("missing ordered parent index"))?;
                let existing = staged.tables[child].ordered_indexes.iter().find(|i| {
                    i.columns == parent_index.columns
                        && i.order == parent_index.order
                        && i.predicate.is_none()
                        && i.expressions.is_none()
                        && i.include.is_none()
                        && !staged.partitions.indexes.contains_key(i.name.as_ref())
                });
                let index = if let Some(index) = existing {
                    if staged.partitioned(child) {
                        return Err(SqlError::new(
                            "0A000",
                            "reusing an existing subpartition index tree is unsupported",
                        ));
                    }
                    index.name.to_string()
                } else {
                    let table = RelationName::new(Some("public".into()), child.to_owned());
                    let index = staged.index_name(&table, None, &columns, &kind)?;
                    create_one(
                        &mut staged,
                        Some(index.clone()),
                        table,
                        columns.clone(),
                        kind.clone(),
                        context,
                        false,
                    )?;
                    index
                };
                staged
                    .partitions
                    .indexes
                    .insert(index.clone(), base.clone());
                parents.insert(child.to_owned(), index);
            }
            staged.validate()?;
            *catalog = staged;
            return Ok(Output::command("CREATE INDEX"));
        }
    }
    create_one(catalog, name, relation, columns, kind, context, false)
}

pub(super) fn create_one(
    catalog: &mut Catalog,
    name: Option<String>,
    relation: RelationName,
    columns: Vec<String>,
    kind: IndexKind,
    context: EvaluationContext,
    retain_invalid: bool,
) -> Result<Output> {
    let mut failure = None;
    require_writable_with_path(&relation, context.search_path, "table")?;
    let name = catalog.index_name(&relation, name.as_deref(), &columns, &kind)?;
    require_writable(&RelationName::new(None, name.clone()))?;
    let target = table(catalog, &relation)?;
    target.reject_virtual()?;
    let mut columns = columns;
    let circle = if let IndexKind::Gist(n, _, Some(expr), _, _) = &kind {
        if *n != 2 {
            return Err(SqlError::new(
                "0A000",
                "circle expression requires two GiST keys",
            ));
        }
        columns.remove(0);
        let key = bind::bind_with_context(expr, &target.columns, context.into())?;
        Some(gist::expression::circle(&key).ok_or_else(|| {
            SqlError::new("0A000", "expected circle(point column, constant radius)")
        })?)
    } else {
        None
    };
    let range_key = if let IndexKind::SpGist(_, Some(expression), _) = &kind {
        let key = bind::bind_with_context(expression, &target.columns, context.into())?;
        Some(gist::range::expression(&key).ok_or_else(|| {
            SqlError::new(
                "0A000",
                "SP-GiST range expression requires int4range(column, column + integer constant)",
            )
        })?)
    } else {
        None
    };
    let columns = columns
        .iter()
        .enumerate()
        .map(|(position, name)| {
            if matches!(&kind,IndexKind::Brin(_,_,Some(_))) { return Ok(0); }
            if position == 0 {
                if let Some((slot, _)) = range_key {
                    return Ok(slot);
                }
            }
            if matches!(&kind,IndexKind::Unique{numeric_keys,..} if numeric_keys.iter().any(|(pos,key)|*pos==position && matches!(key,crate::sql::parser::NumericKey::Constant(_)))) {
                return Ok(target.columns.len());
            }
            if let IndexKind::Ordinary { expressions, .. } = &kind {
                if let Some(slot) = expressions.iter().position(|(key, _)| *key == position) {
                    return Ok(target.columns.len() + slot);
                }
            }
            if inheritance::system_column(name) {
                index_predicate::check_system_key(&kind, position, name)?;
            }
            target
                .columns
                .iter()
                .position(|column| &column.name == name)
                .ok_or_else(|| SqlError::new("42703", format!("column \"{name}\" does not exist")))
        })
        .collect::<Result<Vec<_>>>()?;
    let alias = if let IndexKind::Gist(_, _, _, _, Some(method)) = &kind {
        let method = method.as_ref();
        let registered = catalog.methods.get(method).ok_or_else(|| {
            SqlError::new(
                "42704",
                format!(r#"access method "{method}" does not exist"#),
            )
        })?;
        if registered.heap() {
            return Err(SqlError::new(
                "55000",
                format!(r#"access method "{method}" is not of type INDEX"#),
            ));
        }
        let ty = target.columns[columns[0]].ty;
        if ty != crate::sql::geometry::spatial::BOX || registered.box_class.is_none() {
            return Err(SqlError::new("42704",format!(r#"data type {} has no default operator class for access method "{method}""#,ty.display_name())).hint("You must specify an operator class for the index or define a default operator class for the data type."));
        }
        Some(registered.oid)
    } else {
        None
    };
    if matches!(kind, IndexKind::Gist(..) | IndexKind::InetGist) {
        let inet = columns
            .first()
            .is_some_and(|&i| target.columns[i].ty == Type::Inet);
        if matches!(kind, IndexKind::InetGist) != inet {
            return Err(SqlError::new(
                "42704",
                "GiST inet keys require the inet_ops operator class",
            ));
        }
    }
    let btree_keys = match &kind {
        IndexKind::Ordinary { order, .. } => order.len(),
        IndexKind::Unique { include, .. } => columns.len() - include,
        IndexKind::Gin(..)
        | IndexKind::Hash { .. }
        | IndexKind::Brin(..)
        | IndexKind::Rtree
        | IndexKind::InetGist
        | IndexKind::Gist(..)
        | IndexKind::SpGist(..) => 0,
    };
    for column in columns.iter().take(btree_keys) {
        if target
            .columns
            .get(*column)
            .is_some_and(|c| c.ty == Type::Json)
        {
            return Err(SqlError::new(
                "42704",
                "data type json has no default operator class for access method btree",
            ));
        }
    }
    if catalog.relation_oids.contains_key(&name) {
        return Err(SqlError::new(
            "42P07",
            format!("relation \"{name}\" already exists"),
        ));
    }
    let mut proposed = catalog.clone();
    let oid = proposed.reserve_relation_oid()?;
    proposed.relation_oids.insert(name.clone(), oid);
    let owner = proposed
        .tables
        .get_mut(&relation.name)
        .expect("resolved table");
    match kind {
        IndexKind::Rtree | IndexKind::InetGist | IndexKind::Gist(..) | IndexKind::SpGist(..) => {
            if circle.is_some_and(|(i, _)| columns.as_slice() != [i]) {
                return Err(SqlError::new(
                    "0A000",
                    "circle expression requires the same point as second key",
                ));
            }
            let mut idx = gist::Definition::build(
                name,
                &columns,
                target,
                (
                    matches!(kind, IndexKind::SpGist(..)),
                    matches!(kind, IndexKind::SpGist(_, _, true)),
                ),
                range_key.map(|(_, offset)| offset),
                if let IndexKind::SpGist(f, ..) = kind {
                    f
                } else {
                    None
                },
                if let IndexKind::Gist(keys, options, _, lengths, _) = kind {
                    (keys - usize::from(circle.is_some()), options, lengths)
                } else if matches!(kind, IndexKind::InetGist) {
                    (columns.len(), vec![], Vec::new())
                } else {
                    (1, Vec::new(), Vec::new())
                },
            )?;
            idx.alias = alias;
            idx.circle_radius = circle.map(|(_, r)| r);
            owner.gist_indexes.push(idx)
        }
        IndexKind::Brin(pages, _, Some(sql)) => {
            owner.brin_indexes.push(brin::Definition::expression(
                name,
                target,
                pages,
                sql,
                EvaluationContext {
                    routines: Some(&catalog.routines),
                    ..context
                },
            )?)
        }
        IndexKind::Brin(pages, classes, None) => owner.brin_indexes.push(brin::Definition::build(
            name, &columns, target, pages, classes,
        )?),
        IndexKind::Gin(options) => {
            let mut index = gin_array::Definition::build(
                name,
                &columns,
                target,
                catalog.enum_types().scalar_gin.as_ref(),
                context.scans.maintenance_work_mem_kb,
            )?;
            if !options.is_empty() {
                index.set_options(target, options)?;
            }
            owner.gin_indexes.push(index);
        }
        IndexKind::Hash {
            class,
            predicate,
            fillfactor,
        } => {
            if let Some(class) = class {
                gin_array::resolve(catalog, &class, target.columns[columns[0]].ty)?;
            }
            owner.gin_indexes.push(gin_array::Definition::hash(
                name,
                &columns,
                target,
                predicate,
                fillfactor,
                context.scans.maintenance_work_mem_kb,
            )?);
        }
        IndexKind::Unique {
            order,
            dedup,
            only: _,
            include,
            classes,
            c_collation,
            posix_collation,
            lower_keys,
            upper_keys,
            md5_keys,
            numeric_keys,
            date_keys,
            concat_keys,
            coalesce_keys,
            nulls_not_distinct,
            predicate,
        } => {
            let concat_keys = concat_keys
                .into_iter()
                .map(|(position, right, form)| {
                    let slot = target
                        .columns
                        .iter()
                        .position(|col| col.name == right)
                        .ok_or_else(|| {
                            SqlError::new("42703", format!("column \"{right}\" does not exist"))
                        })?;
                    Ok((position, slot, form))
                })
                .collect::<Result<Vec<_>>>()?;
            let mut pattern_keys = Vec::new();
            for class in classes {
                let position = class.position;
                let ty = if columns[position] == target.columns.len() {
                    Type::Int4
                } else if lower_keys.contains(&position)
                    || concat_keys.iter().any(|(i, _, _)| *i == position)
                    || upper_keys.contains(&position)
                    || md5_keys.contains(&position)
                {
                    Type::Text
                } else if date_keys.contains(&position) {
                    Type::Date
                } else {
                    target.columns[columns[position]].ty
                };
                match btree_class::resolve(catalog, &class, ty)? {
                    None => {}
                    Some(crate::sql::parser::TextOrder::TextPattern) if ty == Type::Text => {
                        pattern_keys.push(position)
                    }
                    Some(_) => {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported unique index operator class",
                        ));
                    }
                }
            }
            let mut columns = columns;
            let payload = columns.split_off(columns.len() - include);
            let mut definition = Definition {
                invalid: false,
                order: order
                    .iter()
                    .any(|o| o.descending || o.nulls_first)
                    .then(|| order.into_boxed_slice()),
                dedup,
                name,
                columns,
                include: payload,
                constraint: None,
                nulls_not_distinct,
                concat_keys: (!concat_keys.is_empty()).then(|| concat_keys.into_boxed_slice()),
                coalesce_keys: (!coalesce_keys.is_empty())
                    .then(|| coalesce_keys.into_boxed_slice()),
                statistics: None,
                attribute_stats: vec![],
                numeric_keys: (!numeric_keys.is_empty()).then(|| numeric_keys.into_boxed_slice()),
                date_keys: (!date_keys.is_empty()).then(|| date_keys.into_boxed_slice()),
                md5_keys: (!md5_keys.is_empty()).then(|| md5_keys.into_boxed_slice()),
                posix_collation: (!posix_collation.is_empty())
                    .then(|| posix_collation.into_boxed_slice()),
                c_collation: (!c_collation.is_empty()).then(|| c_collation.into_boxed_slice()),
                pattern_keys: (!pattern_keys.is_empty()).then(|| pattern_keys.into_boxed_slice()),
                lower_keys: (!lower_keys.is_empty()).then(|| lower_keys.into_boxed_slice()),
                upper_keys: (!upper_keys.is_empty()).then(|| upper_keys.into_boxed_slice()),
                predicate: predicate.map(String::into_boxed_str),
            };
            if let Err(error) = definition.keys(target) {
                let error = build_error(error, &definition.name);
                if !retain_invalid || error.code != "23505" {
                    return Err(error);
                }
                definition.invalid = true;
                failure = Some(error);
            }
            owner.unique_indexes.push(definition);
        }
        IndexKind::Ordinary {
            dedup,
            fillfactor,
            only: _,
            classes,
            predicate,
            mut order,
            expressions,
        } => {
            for class in classes {
                let position = class.position;
                let ty = if order[position].lower {
                    Type::Text
                } else if let Some((_, sql)) = expressions.iter().find(|(key, _)| *key == position)
                {
                    index_predicate::key(sql, &target.columns, Some(catalog.enum_types()))?.ty
                } else {
                    target.columns[columns[position]].ty
                };
                order[position].class = btree_class::resolve(catalog, &class, ty)?;
                if order[position].class.is_some()
                    && (order[position].lower || columns[position] >= target.columns.len())
                {
                    return Err(SqlError::new(
                        "0A000",
                        "nondefault expression index classes are not supported",
                    ));
                }
            }
            let index = ordered_index::Definition::build(
                ordered_index::Build {
                    dedup,
                    name,
                    columns,
                    order,
                    predicate,
                    expressions: expressions.into_iter().map(|(_, sql)| sql).collect(),
                    fillfactor,
                },
                target,
                EvaluationContext {
                    routines: Some(&catalog.routines),
                    enums: Some(catalog.enum_types()),
                    ..context.maintenance()
                },
            )?;
            let rows = index.positions.len();
            let pages = 1 + index.allocation().div_ceil(8192) as i32;
            owner.ordered_indexes.push(index);
            if rows != 0 {
                proposed.set_relation_stats(oid, Some(pages), Some(rows as f32), None, None)?;
            }
        }
    }
    proposed.validate()?;
    *catalog = proposed;
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(Output::command("CREATE INDEX"))
}

pub(super) fn drop(
    catalog: &mut Catalog,
    name: RelationName,
    context: EvaluationContext,
) -> Result<Output> {
    let identity = require_writable_with_path(&name, context.search_path, "index")
        .and_then(|_| catalog.relation_identity(&name))
        .map_err(|error| {
            if error.code == "42P01" {
                SqlError::new("42704", format!("index \"{}\" does not exist", name.name))
            } else {
                error
            }
        })?;
    if catalog.partitions.indexes.contains_key(&name.name)
        || catalog.partitions.indexes.values().any(|i| i == &name.name)
    {
        return Err(SqlError::new(
            "2BP01",
            "index is part of a partition hierarchy",
        ));
    }
    if identity.kind != relation_identity::RelationKind::Index {
        return Err(SqlError::new(
            "42809",
            format!("\"{}\" is not an index", name.name),
        ));
    }
    let owner = catalog
        .tables
        .iter()
        .find(|(_, table)| table.index_names().any(|index| index == name.name))
        .map(|(owner, _)| owner)
        .ok_or_else(|| {
            SqlError::new(
                "2BP01",
                "cannot drop index because a constraint requires it",
            )
        })?;
    if catalog.tables[owner]
        .primary_key
        .as_ref()
        .is_some_and(|pk| pk.name == name.name)
        || catalog.tables[owner]
            .unique_indexes
            .iter()
            .any(|i| i.name == name.name && i.constraint.is_some())
        || catalog.tables[owner]
            .gist_indexes
            .iter()
            .any(|i| i.exclusion && i.name == name.name)
    {
        let index = crate::sql::regclass::quote(&name.name);
        let constraint = &name.name;
        let relation = crate::sql::regclass::quote(owner);
        return Err(SqlError::new(
            "2BP01",
            format!("cannot drop index {index} because constraint {constraint} on table {relation} requires it"),
        ).hint(format!("You can drop constraint {constraint} on table {relation} instead.")));
    }
    catalog.require_no_view_dependents(&name.name)?;
    foreign_key::require_unreferenced(catalog, &name.name, &BTreeSet::new())?;
    let mut proposed = catalog.clone();
    let table = proposed.tables.get_mut(owner).expect("resolved table");
    table.forget_index_marks(&name.name);
    table.gist_indexes.retain(|index| index.name != name.name);
    table.brin_indexes.retain(|index| index.name != name.name);
    table.gin_indexes.retain(|index| index.name != name.name);
    table.unique_indexes.retain(|index| index.name != name.name);
    table
        .ordered_indexes
        .retain(|index| index.name.as_ref() != name.name);
    proposed.relation_oids.remove(&name.name);
    proposed.relation_comments.remove(&identity.oid);
    proposed.relation_estimates.remove(&identity.oid);
    proposed.index_nodes.remove(&identity.oid);
    proposed.description_catalog.take();
    proposed.validate()?;
    *catalog = proposed;
    Ok(Output::command("DROP INDEX"))
}

impl Table {
    pub(super) fn index_order(&self, name: &str) -> Option<&[crate::sql::parser::IndexOrder]> {
        self.ordered_indexes
            .iter()
            .find(|i| i.name.as_ref() == name)
            .and_then(|i| i.order.as_deref())
            .or_else(|| {
                self.unique_indexes
                    .iter()
                    .find(|i| i.name == name)
                    .and_then(|i| i.order.as_deref())
            })
    }
    pub(super) fn exclusion_index(&self, name: &str) -> bool {
        self.gist_indexes
            .iter()
            .any(|i| i.exclusion && i.name == name)
            || self
                .unique_indexes
                .iter()
                .any(|i| i.constraint == Some(table_key::Kind::Exclusion) && i.name == name)
    }
    pub(super) fn index_names(&self) -> impl Iterator<Item = &str> {
        self.primary_key
            .iter()
            .map(|key| key.name.as_str())
            .chain(self.secondary_index_names())
    }

    fn secondary_index_names(&self) -> impl Iterator<Item = &str> {
        self.unique_indexes
            .iter()
            .map(|index| index.name.as_str())
            .chain(self.gist_indexes.iter().map(|index| index.name.as_str()))
            .chain(self.brin_indexes.iter().map(|index| index.name.as_str()))
            .chain(self.gin_indexes.iter().map(|index| index.name.as_str()))
            .chain(self.ordered_indexes.iter().map(|index| index.name.as_ref()))
    }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<Box<[crate::sql::parser::IndexOrder]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) dedup: Option<Box<crate::sql::parser::BtreeDedup>>,
    pub(super) name: String,
    pub(super) columns: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) include: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) constraint: Option<table_key::Kind>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) invalid: bool,
    pub(super) nulls_not_distinct: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) predicate: Option<Box<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) c_collation: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) posix_collation: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pattern_keys: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lower_keys: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) upper_keys: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) md5_keys: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) date_keys: Option<Box<[usize]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) statistics: Option<std::collections::BTreeMap<usize, i16>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) attribute_stats: Vec<attribute_stats::Entry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) numeric_keys: Option<Box<[(usize, crate::sql::parser::NumericKey)]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) concat_keys: Option<Box<[(usize, usize, crate::sql::parser::ConcatForm)]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) coalesce_keys: Option<Box<[(usize, i32)]>>,
}

pub(super) fn options(
    dedup: Option<&crate::sql::parser::BtreeDedup>,
    fillfactor: Option<u8>,
) -> Vec<String> {
    let mut values = Vec::new();
    if let Some(f) = fillfactor {
        values.push(format!("fillfactor={f}"));
    }
    if let Some(d) = dedup {
        let pos = if d.first { 0 } else { values.len() };
        values.insert(pos, format!("deduplicate_items={}", d.value));
    }
    values
}

pub(super) fn build_error(mut e: SqlError, name: &str) -> SqlError {
    if e.code == "23505" {
        e.message = format!("could not create unique index \"{name}\"");
        if let Some(detail) = &mut e.detail {
            if let Some(key) = detail.strip_suffix(" already exists.") {
                *detail = format!("{key} is duplicated.").into();
            }
        }
    }
    e
}

impl Definition {
    fn numeric_type(&self, table: &Table, k: usize) -> Option<Type> {
        use crate::sql::parser::NumericKey;
        let (_, op) = self
            .numeric_keys
            .as_deref()?
            .iter()
            .find(|(pos, _)| *pos == k)?;
        Some(match op {
            NumericKey::TextC => Type::Text,
            NumericKey::Abs => table.columns.get(*self.columns.get(k)?)?.ty,
            _ => Type::Int4,
        })
    }

    pub(super) fn analyze(&mut self, table: &Table) -> Result<()> {
        let Some(keys) = &self.numeric_keys else {
            return Ok(());
        };
        if self.invalid {
            return Ok(());
        }
        let filter =
            index_predicate::Predicate::compile(self.predicate.as_deref(), &table.columns)?;
        for &(k, op) in keys.iter() {
            if self.statistics.as_ref().and_then(|s| s.get(&k)) == Some(&0) {
                continue;
            }
            let ty = self
                .numeric_type(table, k)
                .ok_or_else(|| limit("missing expression type"))?;
            let mut values = BTreeSet::new();
            let (mut total, mut nulls, mut bytes) = (0, 0, 0);
            for row in &table.rows {
                if !filter.matches(row)? {
                    continue;
                }
                total += 1;
                let value = op.evaluate(row.get(self.columns[k]).unwrap_or(&Value::Null))?;
                if value == Value::Null {
                    nulls += 1;
                } else {
                    if let Value::Text(text) = &value {
                        bytes += text.len() + 4;
                    }
                    values.insert(value);
                }
            }
            if total == 0 {
                continue;
            }
            let width = if ty.size() > 0 {
                ty.size() as usize
            } else {
                bytes.checked_div(total - nulls).unwrap_or(0)
            };
            self.attribute_stats
                .retain(|s| s.column != k || s.inherited);
            self.attribute_stats.push(attribute_stats::analyzed_key(
                k,
                total,
                nulls,
                width,
                values.len(),
            ));
        }
        Ok(())
    }

    pub(super) fn casts_text_c(&self, position: usize) -> bool {
        self.numeric_keys
            .as_deref()
            .is_some_and(|keys| keys.contains(&(position, crate::sql::parser::NumericKey::TextC)))
    }
    pub(super) fn constant_at(&self, position: usize) -> Option<i32> {
        self.numeric_keys
            .as_deref()?
            .iter()
            .find_map(|&(pos, key)| match key {
                crate::sql::parser::NumericKey::Constant(n) if pos == position => Some(n),
                _ => None,
            })
    }
    pub(super) fn attributes(&self) -> Vec<usize> {
        let mut attributes: Vec<_> = self.columns.iter().map(|c| c + 1).collect();
        for keys in [
            &self.lower_keys,
            &self.upper_keys,
            &self.md5_keys,
            &self.date_keys,
        ]
        .into_iter()
        .flatten()
        {
            for &position in keys.iter() {
                attributes[position] = 0;
            }
        }
        if let Some(keys) = &self.numeric_keys {
            for &(position, _) in keys.iter() {
                attributes[position] = 0;
            }
        }
        if let Some(keys) = &self.concat_keys {
            for &(position, _, _) in keys.iter() {
                attributes[position] = 0;
            }
        }
        if let Some(keys) = &self.coalesce_keys {
            for &(position, _) in keys.iter() {
                attributes[position] = 0;
            }
        }
        attributes.extend(self.include.iter().map(|i| i + 1));
        attributes
    }

    pub(super) fn supports_reference(&self, column: usize) -> bool {
        self.constraint != Some(table_key::Kind::Exclusion) && self.matches_key(&[column])
    }

    pub(super) fn simple_partition_key(&self) -> bool {
        self.matches_key(&self.columns)
            && self.include.is_empty()
            && !self.nulls_not_distinct
            && self.c_collation.is_none()
            && self.posix_collation.is_none()
            && self.pattern_keys.is_none()
            && self.constraint != Some(table_key::Kind::Exclusion)
    }

    pub(super) fn matches_key(&self, key: &[usize]) -> bool {
        !self.invalid
            && self.columns.len() == key.len()
            && self.columns.iter().all(|k| key.contains(k))
            && self.predicate.is_none()
            && self.lower_keys.is_none()
            && self.upper_keys.is_none()
            && self.md5_keys.is_none()
            && self.date_keys.is_none()
            && self.numeric_keys.is_none()
            && self.concat_keys.is_none()
            && self.coalesce_keys.is_none()
    }

    pub(super) fn bytes(&self) -> usize {
        self.name.len()
            + self.statistics.as_ref().map_or(0, |s| 64 + s.len() * 32)
            + self
                .attribute_stats
                .iter()
                .map(attribute_stats::Entry::bytes)
                .sum::<usize>()
            + self
                .dedup
                .as_deref()
                .map_or(0, |d| std::mem::size_of_val(d) + d.value.len())
            + self.order.as_deref().map_or(0, std::mem::size_of_val)
            + (self.columns.len() + self.include.len()) * std::mem::size_of::<usize>()
            + 64
            + [
                self.c_collation.as_deref(),
                self.posix_collation.as_deref(),
                self.pattern_keys.as_deref(),
                self.lower_keys.as_deref(),
                self.upper_keys.as_deref(),
                self.md5_keys.as_deref(),
                self.date_keys.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(|keys| std::mem::size_of_val(keys) + 16)
            .sum::<usize>()
            + self
                .concat_keys
                .as_deref()
                .map_or(0, |keys| std::mem::size_of_val(keys) + 16)
            + self
                .coalesce_keys
                .as_deref()
                .map_or(0, |keys| std::mem::size_of_val(keys) + 16)
            + self
                .numeric_keys
                .as_deref()
                .map_or(0, |v| std::mem::size_of_val(v) + 16)
            + self.predicate.as_ref().map_or(0, |sql| sql.len() + 16)
    }

    pub(super) fn keys(
        &self,
        table: &Table,
    ) -> Result<(index_predicate::Predicate, primary_key::Keys)> {
        if self.order.as_ref().is_some_and(|keys| {
            keys.len() != self.columns.len() || keys.iter().any(|o| o.lower || o.class.is_some())
        }) {
            return Err(limit("invalid stored unique index ordering"));
        }
        if let Some(config) = &self.dedup {
            config.enabled()?;
        }
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored unique index name"));
        }
        if self.columns.len() + self.include.len() > 32
            || self.include.iter().any(|&i| i >= table.columns.len())
        {
            return Err(limit("invalid unique INCLUDE columns"));
        }
        // Integer literals occupy a virtual slot immediately after the heap columns.
        let width = table.columns.len();
        for (i, &column) in self.columns.iter().enumerate() {
            if (column == width) != self.constant_at(i).is_some() {
                return Err(limit("invalid constant key slot"));
            }
        }
        let mut keys =
            primary_key::Keys::unique(self.columns.clone(), width + 1, self.nulls_not_distinct)?;
        // In the supported deterministic text ordering, pattern and
        // default operators use the same exact string equality.
        if let (Some(c), Some(posix)) = (&self.c_collation, &self.posix_collation)
            && c.iter().any(|key| posix.contains(key))
        {
            return Err(limit("duplicate key collation"));
        }
        for positions in [&self.c_collation, &self.posix_collation, &self.pattern_keys]
            .into_iter()
            .flatten()
        {
            if positions.is_empty()
                || positions.windows(2).any(|p| p[0] >= p[1])
                || positions.iter().any(|p| {
                    self.columns
                        .get(*p)
                        .and_then(|i| table.columns.get(*i))
                        .is_none_or(|col| !matches!(col.ty, Type::Text | Type::Varchar(_)))
                })
            {
                return Err(limit("invalid text key positions"));
            }
        }
        if let Some(positions) = &self.upper_keys {
            keys.set_expression(positions, &table.columns, primary_key::Expression::Upper)?;
        }
        if let Some(positions) = &self.lower_keys {
            keys.set_expression(positions, &table.columns, primary_key::Expression::Lower)?;
        }
        if let Some(entries) = &self.numeric_keys {
            if entries.is_empty() || entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
                return Err(limit("invalid numeric key positions"));
            }
            for &(position, key) in entries.iter() {
                keys.set_expression(
                    &[position],
                    &table.columns,
                    primary_key::Expression::Numeric(key),
                )?;
            }
        }
        if let Some(entries) = &self.concat_keys {
            if entries.is_empty() || entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
                return Err(limit("invalid concatenation key positions"));
            }
            for &(position, right, form) in entries.iter() {
                keys.set_expression(
                    &[position],
                    &table.columns,
                    primary_key::Expression::Concat(right, form),
                )?;
            }
        }
        if let Some(entries) = &self.coalesce_keys {
            if entries.is_empty() || entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
                return Err(limit("invalid COALESCE key positions"));
            }
            for &(position, fallback) in entries.iter() {
                keys.set_expression(
                    &[position],
                    &table.columns,
                    primary_key::Expression::Coalesce(fallback),
                )?;
            }
        }
        if let Some(positions) = &self.date_keys {
            keys.set_expression(positions, &table.columns, primary_key::Expression::Date)?;
        }
        if let Some(positions) = &self.md5_keys {
            keys.set_expression(positions, &table.columns, primary_key::Expression::Md5)?;
        }
        if !attribute_stats::valid_entries(&self.attribute_stats, |k| self.numeric_type(table, k)) {
            return Err(limit("invalid unique index expression statistics"));
        }
        if let Some(stats) = &self.statistics {
            let attrs = self.attributes();
            if stats.is_empty()
                || stats.iter().any(|(&k, v)| {
                    k >= self.columns.len() || attrs[k] != 0 || !(0..=10000).contains(v)
                })
            {
                return Err(limit("invalid unique index statistics target"));
            }
        }
        for column in &self.columns {
            if *column == width {
                continue;
            }
            super::super::array_cast::require_concrete(table.columns[*column].ty)?;
            if table.columns[*column].ty == Type::Json {
                return Err(limit("unsupported stored unique index key type"));
            }
        }
        if !self.attributes().contains(&0)
            || ((self.lower_keys.is_some()
                || self.upper_keys.is_some()
                || self.concat_keys.is_some()
                || self.numeric_keys.is_some())
                && self.numeric_keys.as_ref().is_none_or(|keys| {
                    keys.iter().all(|(_, key)| {
                        matches!(
                            key,
                            crate::sql::parser::NumericKey::Abs
                                | crate::sql::parser::NumericKey::TextC
                                | crate::sql::parser::NumericKey::Divide(_)
                        )
                    })
                })
                && self.date_keys.is_none()
                && self.coalesce_keys.is_none()
                && self.md5_keys.is_none())
        {
            keys.describe(&self.name, table);
            keys.exclusion = self.constraint == Some(table_key::Kind::Exclusion);
        }
        let predicate =
            index_predicate::Predicate::compile(self.predicate.as_deref(), &table.columns)?;
        if self.invalid {
            if self.constraint.is_some() {
                return Err(limit("invalid unique index cannot back a constraint"));
            }
            return Ok((predicate, keys));
        }
        for row in &table.rows {
            if row.len() != table.columns.len() {
                return Err(limit("invalid stored row width"));
            }
            if predicate.matches(row)? {
                keys.insert(row)?;
            }
        }
        Ok((predicate, keys))
    }
}

#[test]
fn coalesce_recovery_revalidates_fallbacks_against_existing_rows() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE categories (id int, label text)", &mut catalog).unwrap();
    run(
        "INSERT INTO categories VALUES (NULL,'a'),(7,'a')",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE UNIQUE INDEX ON categories (coalesce(id,-1), label)",
        &mut catalog,
    )
    .unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    for entries in [
        vec![],
        vec![(0, 7)],
        vec![(0, 0), (0, 1)],
        vec![(1, 0)],
        vec![(2, 0)],
    ] {
        let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
        restored
            .tables
            .get_mut("categories")
            .unwrap()
            .unique_indexes[0]
            .coalesce_keys = Some(entries.into());
        assert!(restored.validate().is_err());
    }
}

#[test]
fn date_expression_recovery_rejects_invalid_positions_and_non_timestamp_sources() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE visits (actor int, ts timestamp, zoned timestamptz)",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE UNIQUE INDEX ON visits (actor, (ts::date), zoned)",
        &mut catalog,
    )
    .unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    for positions in [vec![], vec![0], vec![1, 1], vec![2], vec![3]] {
        let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
        restored.tables.get_mut("visits").unwrap().unique_indexes[0].date_keys =
            Some(positions.into());
        assert!(restored.validate().is_err());
    }
}

#[test]
fn lower_keys_reject_unsupported_inputs_before_publication() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE labels (id int, name text)", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for key in [
        "lower(id::text)",
        "lower(lower(name))",
        "lower(name::varchar(2))",
        "lower('constant')",
        "lower($1)",
    ] {
        let sql = format!("CREATE UNIQUE INDEX invalid ON labels ({key})");
        assert!(run(&sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn partial_unique_keys_charge_only_matching_rows() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE jobs (id int, active bool)", &mut catalog).unwrap();
    run(
        "CREATE UNIQUE INDEX ON jobs (id) WHERE active",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO jobs VALUES (1,false),(1,NULL)", &mut catalog).unwrap();
    let table = &catalog.tables["jobs"];
    let index = &table.unique_indexes[0];
    assert_eq!(index.keys(table).unwrap().1.bytes(), 0);
    let mut full = index.clone();
    full.predicate = None;
    assert!(index.bytes() >= full.bytes() + "active".len());
    assert!(
        !serde_json::to_value(full)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("predicate")
    );

    run("INSERT INTO jobs VALUES (1,true)", &mut catalog).unwrap();
    let table = catalog.tables.get_mut("jobs").unwrap();
    let index = &table.unique_indexes[0];
    assert!(index.keys(table).unwrap().1.bytes() > 0);
    table.rows.extend(vec![vec![Value::Integer(2)]]);
    assert!(index.keys(table).is_err());
}

#[test]
fn unique_null_policy_and_composite_keys() {
    let mut distinct = primary_key::Keys::unique(vec![0, 1], 2, false).unwrap();
    let mut equal = primary_key::Keys::unique(vec![0, 1], 2, true).unwrap();
    let nullable = [Value::Integer(1), Value::Null];
    distinct.insert(&nullable).unwrap();
    distinct.insert(&nullable).unwrap();
    equal.insert(&nullable).unwrap();
    assert_eq!(equal.insert(&nullable).unwrap_err().code, "23505");
    equal.insert(&[Value::Integer(2), Value::Null]).unwrap();
    let non_null = [Value::Integer(1), Value::Integer(2)];
    for keys in [&mut distinct, &mut equal] {
        keys.insert(&non_null).unwrap();
        assert_eq!(keys.insert(&non_null).unwrap_err().code, "23505");
    }
    let mut repeated = primary_key::Keys::unique(vec![0, 0], 1, false).unwrap();
    repeated.insert(&[Value::Integer(1)]).unwrap();
    assert_eq!(
        repeated.insert(&[Value::Integer(1)]).unwrap_err().code,
        "23505"
    );
}

#[test]
fn combined_key_budget_rejects_before_retention() {
    let mut first = primary_key::Keys::unique(vec![0], 1, true).unwrap();
    let mut second = primary_key::Keys::unique(vec![0], 1, true).unwrap();
    let mut retained = MAX_BYTES - 100;
    first
        .insert_budgeted(&[Value::Integer(1)], &mut retained)
        .unwrap();
    let before = retained;
    assert_eq!(
        second
            .insert_budgeted(&[Value::Integer(2)], &mut retained)
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(retained, before);
    assert_eq!(second.bytes(), 0);
}

#[test]
fn index_names_cannot_shadow_system_catalogs() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE indexed (a int)", &mut catalog).unwrap();
    let error = run("CREATE UNIQUE INDEX pg_type ON indexed (a)", &mut catalog)
        .err()
        .unwrap();
    assert_eq!(error.code, "0A000");
    assert!(!catalog.relation_oids.contains_key("pg_type"));
}

#[test]
fn stored_indexes_enforce_batches_and_validate_recovery() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE indexed (a int,b int)", &mut catalog).unwrap();
    run(
        "INSERT INTO indexed VALUES (1,NULL),(1,NULL),(1,2)",
        &mut catalog,
    )
    .unwrap();
    catalog
        .tables
        .get_mut("indexed")
        .unwrap()
        .unique_indexes
        .push(Definition {
            include: vec![],
            constraint: None,
            name: "indexed_pair".into(),
            columns: vec![0, 1],
            invalid: false,
            nulls_not_distinct: false,
            posix_collation: None,
            c_collation: None,
            pattern_keys: None,
            order: None,
            dedup: None,
            lower_keys: None,
            upper_keys: None,
            md5_keys: None,
            numeric_keys: None,
            statistics: None,
            attribute_stats: vec![],
            date_keys: None,
            concat_keys: None,
            coalesce_keys: None,
            predicate: None,
        });
    let oid = catalog.reserve_relation_oid().unwrap();
    catalog.relation_oids.insert("indexed_pair".into(), oid);
    catalog.validate().unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    restored.validate().unwrap();
    assert_eq!(
        run("INSERT INTO indexed VALUES (2,3),(1,2)", &mut restored)
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    let copy = prepare_insert(
        RelationName::new(None, "indexed".into()),
        None,
        vec![],
        &restored,
        &[],
    )
    .unwrap()
    .with_copy_rows(
        vec![
            vec![Some("2".into()), Some("3".into())],
            vec![Some("2".into()), Some("3".into())],
        ],
        &restored,
    )
    .unwrap();
    assert_eq!(
        copy.execute_with_context(&mut restored, &[], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    run(
        "INSERT INTO indexed VALUES (NULL,2),(NULL,2)",
        &mut restored,
    )
    .unwrap();
    let mut corrupt = restored.clone();
    corrupt.tables.get_mut("indexed").unwrap().unique_indexes[0].nulls_not_distinct = true;
    assert_eq!(corrupt.validate().unwrap_err().code, "23505");
    corrupt = restored.clone();
    corrupt.tables.get_mut("indexed").unwrap().unique_indexes[0].columns = vec![2];
    assert!(corrupt.validate().is_err());
    corrupt = restored.clone();
    corrupt.relation_oids.remove("indexed_pair");
    assert!(corrupt.validate().is_err());
    run("DROP TABLE indexed", &mut restored).unwrap();
    assert!(!restored.relation_oids.contains_key("indexed_pair"));
    restored.validate().unwrap();
}

#[test]
fn index_capacity_is_atomic_and_reusable_across_tables() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE first_table (a int)", &mut catalog).unwrap();
    run("CREATE TABLE second_table (b int)", &mut catalog).unwrap();
    for i in 0..MAX_INDEXES {
        let name = format!("idx_{i}");
        let oid = catalog.reserve_relation_oid().unwrap();
        catalog.relation_oids.insert(name.clone(), oid);
        catalog
            .tables
            .get_mut("first_table")
            .unwrap()
            .unique_indexes
            .push(Definition {
                include: vec![],
                constraint: None,
                name,
                columns: vec![0],
                invalid: false,
                nulls_not_distinct: false,
                posix_collation: None,
                c_collation: None,
                pattern_keys: None,
                order: None,
                dedup: None,
                lower_keys: None,
                upper_keys: None,
                md5_keys: None,
                numeric_keys: None,
                statistics: None,
                attribute_stats: vec![],
                date_keys: None,
                concat_keys: None,
                coalesce_keys: None,
                predicate: None,
            });
    }
    catalog.validate().unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    let ordinary = "CREATE INDEX ON second_table (b)";
    assert_eq!(run(ordinary, &mut catalog).err().unwrap().code, "54000");
    let create = "CREATE UNIQUE INDEX ON second_table (b)";
    assert_eq!(run(create, &mut catalog).err().unwrap().code, "54000");
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    run("DROP INDEX idx_0", &mut catalog).unwrap();
    run(create, &mut catalog).unwrap();
    catalog.validate().unwrap();
}
