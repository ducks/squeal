use super::*;
use crate::sql::relation::unqualified;

impl Catalog {
    pub(in crate::sql) fn lock_targets(
        &self,
        name: &RelationName,
        only: bool,
        mode: &str,
        context: EvaluationContext<'_>,
    ) -> Result<BTreeSet<u32>> {
        require_writable_with_path(name, context.search_path, "relation")?;
        let mut todo = vec![(name.name.as_str(), context.role_oid.unwrap_or(10))];
        let mut locked = BTreeSet::new();
        let mut visited = BTreeSet::new();
        while let Some((target, actor)) = todo.pop() {
            let view = self.views.get(target);
            if view.is_none() && !self.tables.contains_key(target) {
                return Err(SqlError::new(
                    "42P01",
                    format!("relation \"{}\" does not exist", unqualified(target)),
                ));
            }
            let oid = self.relation_oids[target];
            let owner = self.relation_owner(oid);
            if !self.effective_role(Some(actor))?.1
                && !self.namespaces.acls.inherits(actor, owner)
                && !self.namespaces.acls.may_lock(actor, oid, mode)
            {
                let kind = if view.is_some() { "view" } else { "table" };
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for {kind} {}", unqualified(target)),
                ));
            }
            if !visited.insert(oid) {
                continue;
            }
            locked.insert(oid);
            if let Some(def) = view {
                let stored = view_query::StoredQuery::decode(def.as_bytes())?;
                for id in stored.dependency_oids() {
                    let (key, _) = self
                        .relation_oids
                        .iter()
                        .find(|(_, o)| **o == id)
                        .ok_or_else(|| limit("view lock dependency is missing"))?;
                    todo.push((
                        key,
                        if stored.security_invoker {
                            actor
                        } else {
                            owner
                        },
                    ));
                }
            } else if !only {
                locked.extend(
                    self.descendants(target)
                        .iter()
                        .map(|n| self.relation_oids[*n]),
                );
            }
        }
        Ok(locked)
    }

    pub(super) fn snapshot_view_select(
        &self,
        names: &BTreeSet<&RelationName>,
        budget: usize,
        path: super::super::SearchPath,
    ) -> Result<Option<SelectSnapshot>> {
        if !names.iter().any(|name| {
            path.public_visible(name.schema.as_deref()) && self.views.contains_key(&name.name)
        }) {
            return Ok(None);
        }
        let mut views = BTreeSet::new();
        let mut tables = BTreeSet::new();
        let mut identities = BTreeMap::new();
        let mut pending: Vec<_> = names.iter().map(|&name| (name.clone(), path)).collect();
        let mut extra = 0usize;
        while let Some((mut name, source_path)) = pending.pop() {
            if let Some(definition) = self
                .views
                .get(&name.name)
                .filter(|_| source_path.public_visible(name.schema.as_deref()))
            {
                if !views.insert(name.name.clone()) {
                    continue;
                }
                extra = extra
                    .checked_add(512 + name.name.len() + definition.len() * 2)
                    .filter(|bytes| *bytes <= budget)
                    .ok_or_else(|| limit("portal snapshot memory limit exceeded"))?;
                identities.insert(name.name.clone(), self.relation_identity(&name)?.oid);
                let stored = view_query::StoredQuery::decode(definition.as_bytes())?;
                // Validate cycles, expansion limits and frozen descriptors before traversal.
                stored.prepare(
                    self,
                    BindingContext {
                        search_path: source_path,
                        ..BindingContext::default()
                    },
                )?;
                for oid in stored.dependency_oids() {
                    let (name, _) = self
                        .relation_oids
                        .iter()
                        .find(|(_, id)| **id == oid)
                        .ok_or_else(|| limit("view snapshot dependency is missing"))?;
                    identities.insert(name.clone(), oid);
                }
                let query = stored.resolved_query(self)?;
                let mut dependencies = BTreeSet::new();
                collect_query_sources(&query, &mut dependencies)?;
                pending.extend(
                    dependencies
                        .into_iter()
                        .map(|source| (source.clone(), super::super::SearchPath::Public)),
                );
            } else {
                // Resolve each spelling before deduplication, including invisible aliases.
                table_with_path(self, &name, source_path)?;
                if self.tables.contains_key(&name.name)
                    && source_path.public_visible(name.schema.as_deref())
                {
                    name.schema = Some("public".into());
                }
                tables.insert(name);
            }
        }
        extra = extra
            .checked_add(
                identities
                    .keys()
                    .map(|name| relation_identity::entry_bytes(name))
                    .sum::<usize>(),
            )
            .ok_or_else(|| limit("portal snapshot memory limit exceeded"))?;
        let remaining = budget
            .checked_sub(extra)
            .ok_or_else(|| limit("portal snapshot memory limit exceeded"))?;
        let mut snapshot = self.snapshot_tables_with_path(
            tables.iter().collect(),
            remaining,
            super::super::SearchPath::Public,
        )?;
        let data =
            std::sync::Arc::get_mut(&mut snapshot.inner).expect("new snapshot has one owner");
        for name in views {
            data.catalog
                .views
                .insert(name.clone(), self.views[&name].clone());
        }
        data.catalog.relation_oids.extend(identities);
        data.payload_bytes += extra;
        Ok(Some(snapshot))
    }

    pub(in super::super) fn has_view(&self, name: &str) -> bool {
        self.views.contains_key(name)
    }

    pub(super) fn create_view(
        &mut self,
        name: RelationName,
        query: Select,
        aliases: Vec<String>,
        replace: bool,
        options: crate::sql::parser::ViewOptions,
        context: BindingContext,
    ) -> Result<()> {
        if name.schema.is_none() && context.search_path == super::super::SearchPath::Empty {
            return Err(SqlError::new(
                "3F000",
                "no schema has been selected to create in",
            ));
        }
        require_writable_with_path(&name, context.search_path, "view")?;
        let exists = self.views.contains_key(&name.name);
        if self.tables.contains_key(&name.name)
            || self.sequences.contains_key(&name.name)
            || (!exists && self.relation_oids.contains_key(&name.name))
        {
            return Err(if replace {
                SqlError::new("42809", format!("\"{}\" is not a view", name.name))
            } else {
                SqlError::new(
                    "42P07",
                    format!("relation \"{}\" already exists", name.name),
                )
            });
        }
        if exists && !replace {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{}\" already exists", name.name),
            ));
        }
        if self
            .enum_types()
            .resolve(Some("public"), &name.name)
            .is_some()
            || self.enum_types().multirange_named(&name.name).is_some()
            || self.enum_types().vector.owns_name(&name.name)
            || (name.name == "hstore" && self.enum_types().hstore.is_some())
        {
            return Err(SqlError::new(
                "42710",
                format!("type \"{}\" already exists", name.name),
            ));
        }
        let mut stored = view_query::StoredQuery::capture(query, self, context)?;
        stored.security_invoker = options.security_invoker;
        stored.check = options.check;
        stored.set_column_names(&aliases)?;
        let mut names = BTreeSet::new();
        for column in stored.columns() {
            if !names.insert(&column.name) {
                return Err(SqlError::new(
                    "42701",
                    format!("column \"{}\" specified more than once", column.name),
                ));
            }
        }
        if let Some(old) = self.views.get(&name.name) {
            let old = view_query::StoredQuery::decode(old.as_bytes())?;
            if stored.columns().len() < old.columns().len() {
                return Err(SqlError::new("42P16", "cannot drop columns from view"));
            }
            for (old, new) in old.columns().iter().zip(stored.columns()) {
                if old.name != new.name {
                    return Err(SqlError::new(
                        "42P16",
                        format!(
                            "cannot change name of view column \"{}\" to \"{}\"",
                            old.name, new.name
                        ),
                    ));
                }
                if old.ty != new.ty {
                    return Err(SqlError::new(
                        "42P16",
                        format!("cannot change data type of view column \"{}\"", old.name),
                    ));
                }
            }
        }
        let definition = String::from_utf8(stored.encode()?)
            .map_err(|_| limit("invalid view query encoding"))?;
        let mut candidate = self.clone();
        if !exists {
            let oid = candidate.reserve_relation_oid()?;
            candidate.relation_oids.insert(name.name.clone(), oid);
        }
        candidate.views.insert(name.name, definition);
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(super) fn drop_view(
        &mut self,
        name: RelationName,
        path: super::super::SearchPath,
        cascade: bool,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        require_writable_with_path(&name, path, "view")?;
        if self.tables.contains_key(&name.name) || self.sequences.contains_key(&name.name) {
            return Err(SqlError::new(
                "42809",
                format!("\"{}\" is not a view", name.name),
            ));
        }
        if !self.views.contains_key(&name.name) {
            return Err(SqlError::new(
                "42P01",
                format!("view \"{name}\" does not exist"),
            ));
        }
        let mut targets = BTreeSet::from([name.name.clone()]);
        if cascade {
            let mut edges: BTreeMap<u32, Vec<&String>> = BTreeMap::new();
            for (view, def) in &self.views {
                for oid in view_query::StoredQuery::decode(def.as_bytes())?.dependency_oids() {
                    edges.entry(oid).or_default().push(view);
                }
            }
            let mut todo = vec![&name.name];
            while let Some(current) = todo.pop() {
                for child in edges
                    .get(&self.relation_oids[current])
                    .into_iter()
                    .flatten()
                {
                    if targets.insert((*child).clone()) {
                        todo.push(*child);
                    }
                }
            }
            for def in self.materializations.values() {
                if view_query::StoredQuery::decode(def.as_bytes())?
                    .dependency_oids()
                    .any(|id| targets.iter().any(|n| self.relation_oids[n] == id))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "cannot cascade to a materialized view",
                    ));
                }
            }
        } else {
            self.require_no_view_dependents(&name.name)?;
        }
        let mut candidate = self.clone();
        for view in &targets {
            candidate.views.remove(view);
            if let Some(oid) = candidate.relation_oids.remove(view) {
                candidate.namespaces.acls.remove(oid);
                candidate.relation_comments.remove(&oid);
            }
        }
        candidate.class_catalog.take();
        if targets.len() > 1 {
            targets.remove(&name.name);
            let message = if targets.len() == 1 {
                format!(
                    "drop cascades to view {}",
                    unqualified(targets.first().expect("single view"))
                )
            } else {
                format!("drop cascades to {} other objects", targets.len())
            };
            notices.push(SqlError::new("00000", message));
        }
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(super) fn require_no_view_dependents(&self, name: &str) -> Result<()> {
        if let Some(oid) = self.relation_oids.get(name) {
            for (view, definition) in self.views.iter().chain(&self.materializations) {
                // A regclass literal may refer to its own view. Only other objects block DROP.
                if view == name {
                    continue;
                }
                if view_query::StoredQuery::decode(definition.as_bytes())?.depends_on(*oid) {
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop relation {name} because other objects depend on it"),
                    )
                    .detail(format!("view {view} depends on relation {name}")));
                }
            }
        }
        Ok(())
    }

    pub(super) fn view_bytes(&self) -> usize {
        self.views
            .iter()
            .map(|(name, query)| 512 + name.len() + query.len() * 2)
            .sum()
    }

    pub(super) fn validate_views(&self) -> Result<()> {
        if self.views.len() > MAX_RELATIONS || self.view_bytes() > MAX_BYTES {
            return Err(limit("stored views exceed catalog limits"));
        }
        if !self.views.is_empty() && self.relation_format != Some(1) {
            return Err(limit("stored views require relation identities"));
        }
        for (name, definition) in &self.views {
            if name.is_empty()
                || name.contains('\0')
                || system_catalogs::is_reserved(name)
                || self.tables.contains_key(name)
                || self.sequences.contains_key(name)
                || self.enum_types().resolve(Some("public"), name).is_some()
                || self.enum_types().multirange_named(name).is_some()
            {
                return Err(limit("invalid stored view name"));
            }
            let query = view_query::StoredQuery::decode(definition.as_bytes())?;
            if query.check.is_some() && query.insert_target(self)?.is_none() {
                return Err(SqlError::new(
                    "0A000",
                    "WITH CHECK OPTION requires an unfiltered view of one complete table",
                ));
            }
            let mut names = BTreeSet::new();
            if query.columns().is_empty() || query.columns().len() > MAX_COLUMNS {
                return Err(limit("invalid stored view column count"));
            }
            for column in query.columns() {
                if column.qualifier.is_some()
                    || column.name.is_empty()
                    || column.name.contains('\0')
                    || !names.insert(&column.name)
                    || !column.ty.valid_numeric_modifier()
                    || !self.enum_type_valid(column.ty)
                    || matches!(
                        column.ty,
                        Type::Unknown
                            | Type::Record
                            | Type::Base(_)
                            | Type::Cstring
                            | Type::AnyArray
                            | Type::AnyRange
                            | Type::Any
                            | Type::AnyCompatible
                            | Type::AnyCompatibleArray
                            | Type::AnyCompatibleRange
                            | Type::AnyMultiRange
                            | Type::AnyCompatibleMultiRange
                            | Type::AnyElement
                            | Type::AnyEnum
                    )
                {
                    return Err(limit("invalid stored view output descriptor"));
                }
            }
            // Preparation validates bindings but never evaluates expressions or rows.
            if let Err(error) = query.prepare(self, BindingContext::default()) {
                if error.code != "42P17" {
                    return Err(error);
                }
                // A recursive rule has a valid descriptor but cannot be expanded.
                query.prepare(
                    self,
                    BindingContext {
                        view_descriptors: true,
                        ..BindingContext::default()
                    },
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    fn catalog_with_view() -> Catalog {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int, label text)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (1,'first')", &mut catalog).unwrap();
        install(
            &mut catalog,
            "visible_items",
            "SELECT * FROM items WHERE id > 0",
        );
        catalog
    }

    fn install(catalog: &mut Catalog, name: &str, sql: &str) {
        run(&format!("CREATE VIEW {name} AS {sql}"), catalog).unwrap();
        catalog.validate().unwrap();
    }

    #[test]
    fn plain_reads_prune_unused_outputs_and_respect_filter_and_page_evaluation() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE inputs (id int)", &mut catalog).unwrap();
        run("INSERT INTO inputs VALUES (0),(1),(2)", &mut catalog).unwrap();
        run("CREATE VIEW plain AS SELECT id,(CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int AS value FROM inputs", &mut catalog).unwrap();
        assert_eq!(
            run("SELECT id FROM plain ORDER BY id", &mut catalog)
                .unwrap()
                .rows
                .len(),
            3
        );
        assert_eq!(
            run(
                "SELECT p.value FROM plain p WHERE p.id > 0 ORDER BY p.id",
                &mut catalog
            )
            .unwrap()
            .rows,
            [vec![Value::Integer(10)], vec![Value::Integer(10)]]
        );
        assert!(
            run("SELECT value FROM plain LIMIT 0", &mut catalog)
                .unwrap()
                .rows
                .is_empty()
        );
        for sql in [
            "SELECT value FROM plain WHERE id=0",
            "SELECT value FROM plain OFFSET 1 LIMIT 1",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "22P02");
        }
        run(
            "CREATE VIEW filtered AS SELECT id FROM inputs WHERE id > 0",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("SELECT id FROM filtered WHERE id < 2", &mut catalog)
                .unwrap()
                .rows,
            [vec![Value::Integer(1)]]
        );
        run("CREATE VIEW constant AS SELECT 42 AS answer", &mut catalog).unwrap();
        assert_eq!(
            run("SELECT answer FROM constant", &mut catalog)
                .unwrap()
                .rows,
            [vec![Value::Integer(42)]]
        );
        run(
            "CREATE VIEW limited AS SELECT id FROM inputs LIMIT 1",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("SELECT * FROM limited", &mut catalog).unwrap().rows,
            [vec![Value::Integer(0)]]
        );
        run(
            "CREATE VIEW volatile_view AS SELECT gen_random_uuid() AS id",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("SELECT id=id FROM volatile_view", &mut catalog)
                .unwrap()
                .rows,
            [vec![Value::Bool(true)]]
        );
        run(
            "CREATE VIEW sorted_volatile AS SELECT gen_random_uuid() AS id ORDER BY id",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("SELECT id=id FROM sorted_volatile", &mut catalog)
                .unwrap()
                .rows,
            [vec![Value::Bool(true)]]
        );
        let sql = "SELECT p.id FROM plain p JOIN inputs i ON p.id=i.id";
        assert_eq!(run(sql, &mut catalog).unwrap().rows.len(), 3);
    }

    #[test]
    fn joined_views_bound_physical_width_and_retain_volatile_filters() {
        let mut catalog = catalog_with_view();
        for suffix in ["LIMIT 1", "ORDER BY id", "OFFSET 0"] {
            run(
                &format!("CREATE OR REPLACE VIEW bounded AS SELECT id FROM items {suffix}"),
                &mut catalog,
            )
            .unwrap();
            assert_eq!(
                run(
                    "SELECT b.id FROM bounded b JOIN items i ON b.id=i.id",
                    &mut catalog
                )
                .unwrap()
                .rows,
                [vec![Value::Integer(1)]]
            );
        }
        run("CREATE VIEW volatile_filter AS SELECT id FROM items WHERE gen_random_uuid() IS NOT NULL ORDER BY id", &mut catalog).unwrap();
        run(
            "CREATE VIEW nested_volatile AS SELECT id FROM volatile_filter LIMIT 1",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run(
                "SELECT v.id FROM nested_volatile v JOIN items i ON true",
                &mut catalog
            )
            .unwrap()
            .rows,
            [vec![Value::Integer(1)]]
        );
        assert_eq!(
            run(
                "SELECT v.id FROM volatile_filter v JOIN items i ON true",
                &mut catalog
            )
            .unwrap()
            .rows,
            [vec![Value::Integer(1)]]
        );
        let columns = (0..128)
            .map(|i| format!("c{i} int"))
            .collect::<Vec<_>>()
            .join(",");
        run(&format!("CREATE TABLE wide ({columns})"), &mut catalog).unwrap();
        run("CREATE VIEW narrow AS SELECT c0 FROM wide", &mut catalog).unwrap();
        run("SELECT a.c0 FROM narrow a JOIN narrow b ON true JOIN narrow c ON true JOIN narrow d ON true", &mut catalog).unwrap();
        assert_eq!(run("SELECT a.c0 FROM narrow a JOIN narrow b ON true JOIN narrow c ON true JOIN narrow d ON true JOIN narrow e ON true", &mut catalog).err().unwrap().code, "54000");
    }

    #[test]
    fn outer_view_join_stops_on_demand_and_bounds_candidate_work() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE inputs (id int)", &mut catalog).unwrap();
        let values = (0..101)
            .map(|id| format!("({id})"))
            .collect::<Vec<_>>()
            .join(",");
        run(&format!("INSERT INTO inputs VALUES {values}"), &mut catalog).unwrap();
        run(
            "CREATE VIEW projected AS SELECT id,42 AS marker FROM inputs",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(run("SELECT a.id FROM projected a JOIN pg_input_error_info(gen_random_uuid()::text,'int') ON true LIMIT 1", &mut catalog).unwrap().rows, [vec![Value::Integer(0)]]);
        assert_eq!(
            run(
                "SELECT a.id,b.marker FROM projected a LEFT JOIN projected b ON true LIMIT 1",
                &mut catalog
            )
            .unwrap()
            .rows,
            [vec![Value::Integer(0), Value::Integer(42)]]
        );
        assert_eq!(
            run(
                "SELECT a.id,b.marker FROM projected a LEFT JOIN projected b ON true",
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
        let rows = run(
            "SELECT a.id,b.marker FROM projected a LEFT JOIN projected b ON false",
            &mut catalog,
        )
        .unwrap()
        .rows;
        assert_eq!(rows.len(), 101);
        assert!(rows.iter().all(|row| row[1] == Value::Null));
        run(
            "CREATE VIEW bounded AS SELECT * FROM projected LIMIT NULL",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run(
                "SELECT a.id FROM bounded a JOIN bounded b ON a.id=b.id",
                &mut catalog
            )
            .unwrap()
            .rows
            .len(),
            101
        );
        assert_eq!(
            run(
                "SELECT a.id FROM bounded a JOIN bounded b ON a.marker=b.marker LIMIT 1",
                &mut catalog
            )
            .unwrap()
            .rows,
            [vec![Value::Integer(0)]]
        );
        assert_eq!(
            run(
                "SELECT a.id FROM bounded a JOIN bounded b ON a.marker=b.marker",
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
    }

    #[test]
    fn view_snapshot_retains_only_dependencies_and_current_definition() {
        let mut catalog = catalog_with_view();
        run("CREATE TABLE unrelated (id int)", &mut catalog).unwrap();
        let Statement::Select(query) =
            crate::sql::parser::parse("SELECT id FROM visible_items ORDER BY id").unwrap()
        else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&query, usize::MAX).unwrap();
        assert_eq!(snapshot.catalog().tables.len(), 1);
        assert_eq!(snapshot.catalog().views.len(), 1);
        assert!(snapshot.catalog().tables.contains_key("items"));
        assert!(
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes() - 1)
                .is_err()
        );
        run("INSERT INTO items VALUES (2,'second')", &mut catalog).unwrap();
        let old = prepare_select_with_parameters_with_context(
            query.clone(),
            snapshot.catalog(),
            &[],
            BindingContext::default(),
        )
        .unwrap()
        .execute()
        .unwrap();
        assert_eq!(old.rows, [vec![Value::Integer(1)]]);
        let current = prepare_select_with_parameters_with_context(
            query,
            &catalog,
            &[],
            BindingContext::default(),
        )
        .unwrap()
        .execute()
        .unwrap();
        assert_eq!(
            current.rows,
            [vec![Value::Integer(1)], vec![Value::Integer(2)]]
        );
    }

    #[test]
    fn partial_select_retains_rows_without_a_completion_tag() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE input (id int, value text)", &mut catalog).unwrap();
        run("INSERT INTO input VALUES (1,'10'),(2,'bad')", &mut catalog).unwrap();
        run(
            "CREATE VIEW risky AS SELECT id,value::int AS value FROM input",
            &mut catalog,
        )
        .unwrap();
        for (sql, expected_rows, expected_error) in [
            ("SELECT value FROM risky LIMIT 1", 1, None),
            ("SELECT value FROM risky LIMIT 2", 1, Some("22P02")),
            ("SELECT value FROM risky ORDER BY value", 0, Some("22P02")),
        ] {
            let Statement::Select(query) = crate::sql::parser::parse(sql).unwrap() else {
                panic!()
            };
            let plan = prepare_select(query, &catalog).unwrap();
            let (output, failure) = plan.execute_partial(&[], EvaluationContext::default());
            assert_eq!(output.rows.len(), expected_rows, "{sql}");
            assert_eq!(
                failure.as_ref().map(|error| error.code),
                expected_error,
                "{sql}"
            );
            if expected_rows > 0 {
                assert_eq!(output.rows[0], vec![Value::Integer(10)]);
            }
            assert_eq!(output.tag.is_empty(), expected_error.is_some());
        }
    }

    #[test]
    fn joined_view_snapshots_deduplicate_dependencies_and_validate_each_spelling() {
        let mut catalog = catalog_with_view();
        run(
            "CREATE VIEW labels AS SELECT label FROM items",
            &mut catalog,
        )
        .unwrap();
        run("CREATE TABLE extra (id int)", &mut catalog).unwrap();
        run("CREATE TABLE unrelated (id int)", &mut catalog).unwrap();
        let query = |sql| {
            let Statement::Select(query) = crate::sql::parser::parse(sql).unwrap() else {
                panic!()
            };
            query
        };
        let joined = query(
            "SELECT v.id FROM visible_items v JOIN labels l ON true LEFT JOIN extra e ON e.id=v.id",
        );
        let snapshot = catalog.snapshot_for_select(&joined, usize::MAX).unwrap();
        assert_eq!(snapshot.catalog().views.len(), 2);
        assert_eq!(snapshot.catalog().tables.len(), 2);
        assert!(!snapshot.catalog().tables.contains_key("unrelated"));
        assert!(
            catalog
                .snapshot_for_select(&joined, snapshot.payload_bytes() - 1)
                .is_err()
        );
        let once = catalog
            .snapshot_for_select(&query("SELECT * FROM visible_items"), usize::MAX)
            .unwrap();
        let twice = catalog
            .snapshot_for_select(
                &query("SELECT a.id FROM visible_items a JOIN visible_items b ON a.id=b.id"),
                usize::MAX,
            )
            .unwrap();
        assert_eq!(once.payload_bytes(), twice.payload_bytes());
        for sql in [
            "SELECT a.id FROM visible_items a JOIN hidden.items b ON true",
            "SELECT a.id FROM visible_items a JOIN hidden.visible_items b ON true",
        ] {
            assert!(
                catalog
                    .snapshot_for_select(&query(sql), usize::MAX)
                    .is_err()
            );
        }
        assert!(
            catalog
                .snapshot_for_select_with_path(
                    &query("SELECT v.id FROM public.visible_items v JOIN items i ON true"),
                    usize::MAX,
                    super::super::super::SearchPath::Empty
                )
                .is_err()
        );
        assert!(
            catalog
                .snapshot_for_select_with_path(
                    &query("SELECT v.id FROM public.visible_items v JOIN public.items i ON true"),
                    usize::MAX,
                    super::super::super::SearchPath::Empty
                )
                .is_ok()
        );
        run("INSERT INTO items VALUES (2,'second')", &mut catalog).unwrap();
        let output = prepare_select_with_parameters_with_context(
            query("SELECT id FROM visible_items"),
            snapshot.catalog(),
            &[],
            BindingContext::default(),
        )
        .unwrap()
        .execute()
        .unwrap();
        assert_eq!(output.rows, [vec![Value::Integer(1)]]);
    }

    #[test]
    fn replacement_retains_oid_and_requires_unchanged_output_prefix() {
        let mut catalog = catalog_with_view();
        let oid = catalog.relation_oids["visible_items"];
        run(
            "CREATE OR REPLACE VIEW visible_items AS SELECT id,label,1 AS extra FROM items",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(catalog.relation_oids["visible_items"], oid);
        let before = serde_json::to_vec(&catalog).unwrap();
        for (sql, code) in [
            ("CREATE VIEW visible_items AS SELECT 1", "42P07"),
            ("CREATE OR REPLACE VIEW items AS SELECT 1", "42809"),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id,label FROM items",
                "42P16",
            ),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id AS renamed,label,1 AS extra FROM items",
                "42P16",
            ),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id::bigint AS id,label,1 AS extra FROM items",
                "42P16",
            ),
            ("CREATE VIEW bad AS SELECT id,id FROM items", "42701"),
            ("CREATE VIEW bad (a,b) AS SELECT id FROM items", "42601"),
            ("CREATE VIEW bad AS SELECT missing FROM items", "42703"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code, "{sql}");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
        }
        run("DROP VIEW visible_items", &mut catalog).unwrap();
        run(
            "CREATE VIEW visible_items (renamed) AS SELECT id FROM items",
            &mut catalog,
        )
        .unwrap();
        assert!(catalog.relation_oids["visible_items"] > oid);
        let stored =
            view_query::StoredQuery::decode(catalog.views["visible_items"].as_bytes()).unwrap();
        assert_eq!(stored.columns()[0].name, "renamed");
        assert_eq!(
            stored
                .prepare(&catalog, BindingContext::default())
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            [vec![Value::Integer(1)]]
        );
    }

    #[test]
    fn owned_sequence_dependencies_are_checked_before_any_removal() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE owner (id int)", &mut catalog).unwrap();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        run("ALTER SEQUENCE ids OWNED BY owner.id", &mut catalog).unwrap();
        install(
            &mut catalog,
            "sequence_ref",
            "SELECT 'ids'::regclass AS sequence_id",
        );
        let before = serde_json::to_vec(&catalog).unwrap();
        for sql in ["DROP TABLE owner", "DROP SEQUENCE ids"] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "2BP01");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
        }
    }

    #[test]
    fn catalog_roundtrip_preserves_real_query_and_relation_identity() {
        let catalog = catalog_with_view();
        let encoded = serde_json::to_vec(&catalog).unwrap();
        let recovered: Catalog = serde_json::from_slice(&encoded).unwrap();
        recovered.validate().unwrap();
        assert_eq!(catalog.relation_oids, recovered.relation_oids);
        let identity = recovered
            .relation_identity(&RelationName::new(
                Some("public".into()),
                "visible_items".into(),
            ))
            .unwrap();
        assert_eq!(identity.kind, relation_identity::RelationKind::View);
        let query =
            view_query::StoredQuery::decode(recovered.views["visible_items"].as_bytes()).unwrap();
        let output = query
            .prepare(&recovered, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(
            output.rows,
            [vec![Value::Integer(1), Value::Text("first".into())]]
        );
        assert!(recovered.metadata_bytes() >= recovered.views["visible_items"].len() * 2);
    }

    #[test]
    fn delta_replay_retains_definition_and_new_base_rows() {
        let before = catalog_with_view();
        let mut after = before.clone();
        run("INSERT INTO items VALUES (2,'second')", &mut after).unwrap();
        let encoded = serde_json::to_vec(&after.delta_from(&before, 1)).unwrap();
        let delta: delta::CatalogDelta = serde_json::from_slice(&encoded).unwrap();
        let recovered = delta.apply(&before).unwrap();
        assert_eq!(recovered.views, before.views);
        let query =
            view_query::StoredQuery::decode(recovered.views["visible_items"].as_bytes()).unwrap();
        let output = query
            .prepare(&recovered, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(output.rows.len(), 2);
        assert_eq!(
            output.rows[1],
            vec![Value::Integer(2), Value::Text("second".into())]
        );
    }

    #[test]
    fn relation_namespace_and_drop_dependencies_leave_catalog_unchanged() {
        let mut catalog = catalog_with_view();
        let before = serde_json::to_vec(&catalog).unwrap();
        for (sql, code) in [
            ("CREATE TABLE visible_items (id int)", "42P07"),
            ("CREATE SEQUENCE visible_items", "42P07"),
            ("DROP TABLE items", "2BP01"),
            ("DROP TABLE visible_items", "42809"),
            ("DROP SEQUENCE visible_items", "42809"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code, "{sql}");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
        }
    }

    #[test]
    fn recovered_view_metadata_rejects_corruption_and_missing_dependencies() {
        let catalog = catalog_with_view();
        for mutation in 0..5 {
            let mut bad = catalog.clone();
            match mutation {
                0 => {
                    bad.views.insert("visible_items".into(), "{}".into());
                }
                1 => {
                    bad.relation_oids.remove("visible_items");
                }
                2 => {
                    bad.tables.remove("items");
                    bad.relation_oids.remove("items");
                }
                3 => {
                    bad.views
                        .insert("items".into(), bad.views["visible_items"].clone());
                }
                _ => {
                    bad.tables.get_mut("items").unwrap().columns[0].ty = Type::Int8;
                }
            }
            let recovered: Catalog =
                serde_json::from_slice(&serde_json::to_vec(&bad).unwrap()).unwrap();
            assert!(recovered.validate().is_err(), "mutation {mutation}");
        }
        let mut legacy = serde_json::to_value(Catalog::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("views");
        let recovered: Catalog = serde_json::from_value(legacy).unwrap();
        recovered.validate().unwrap();
        assert!(recovered.views.is_empty());
    }

    #[test]
    fn nested_views_retain_transitive_snapshots_and_bound_depth() {
        let mut catalog = catalog_with_view();
        run(
            "CREATE VIEW outer_view AS SELECT id FROM visible_items",
            &mut catalog,
        )
        .unwrap();
        let Statement::Select(query) =
            crate::sql::parser::parse("SELECT id FROM outer_view").unwrap()
        else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&query, usize::MAX).unwrap();
        assert_eq!(snapshot.catalog().views.len(), 2);
        assert_eq!(snapshot.catalog().tables.len(), 1);
        assert!(
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes() - 1)
                .is_err()
        );
        run(
            "CREATE OR REPLACE VIEW visible_items AS SELECT 42 AS id, label FROM items",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("SELECT id FROM outer_view", &mut catalog).unwrap().rows,
            [vec![Value::Integer(42)]]
        );
        assert_eq!(
            prepare_select_with_parameters_with_context(
                query,
                snapshot.catalog(),
                &[],
                BindingContext::default()
            )
            .unwrap()
            .execute()
            .unwrap()
            .rows,
            [vec![Value::Integer(1)]]
        );
        assert_eq!(
            run("DROP VIEW visible_items", &mut catalog)
                .err()
                .unwrap()
                .code,
            "2BP01"
        );
        run("CREATE VIEW depth0 AS SELECT id FROM items", &mut catalog).unwrap();
        for index in 1..=16 {
            run(
                &format!(
                    "CREATE VIEW depth{index} AS SELECT id FROM depth{}",
                    index - 1
                ),
                &mut catalog,
            )
            .unwrap();
        }
        let before = serde_json::to_vec(&catalog).unwrap();
        assert_eq!(
            run(
                "CREATE VIEW depth17 AS SELECT id FROM depth16",
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }

    #[test]
    fn nested_projection_growth_is_bounded_before_catalog_publication() {
        let mut catalog = catalog_with_view();
        run("CREATE VIEW growth0 AS SELECT id FROM items", &mut catalog).unwrap();
        let mut rejected = false;
        for index in 1..=16 {
            let before = serde_json::to_vec(&catalog).unwrap();
            let sql = format!(
                "CREATE VIEW growth{index} AS SELECT coalesce(id,id) AS id FROM growth{}",
                index - 1
            );
            if let Err(error) = run(&sql, &mut catalog) {
                assert_eq!(error.code, "54000");
                assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
                rejected = true;
                break;
            }
        }
        assert!(rejected);
        catalog.validate().unwrap();
    }

    #[test]
    fn conflicting_source_kinds_cannot_recurse_during_catalog_validation() {
        let mut catalog = catalog_with_view();
        let definition = catalog.views.remove("visible_items").unwrap();
        let oid = catalog.relation_oids.remove("visible_items").unwrap();
        catalog.views.insert("a_view".into(), definition.clone());
        catalog.relation_oids.insert("a_view".into(), oid);
        catalog.views.insert("items".into(), definition);
        assert!(catalog.validate().is_err());
    }
}
