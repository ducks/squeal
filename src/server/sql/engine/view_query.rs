use super::*;
use crate::sql::parser::{Expr, ExprKind};

const MAX_QUERY_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredQuery {
    version: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) security_invoker: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) check: Option<crate::sql::parser::CheckOption>,
    query: Select,
    dependencies: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    functions: BTreeSet<u32>,
    columns: Vec<Column>,
}

pub(super) fn expressions(
    expr: &mut Expr,
    visit: &mut impl FnMut(&mut Expr) -> Result<()>,
) -> Result<()> {
    match &mut expr.kind {
        ExprKind::InSelect(e, ..)
        | ExprKind::Cast(e, ..)
        | ExprKind::ExtractEpoch(e)
        | ExprKind::Field(e, _)
        | ExprKind::BitNot(e)
        | ExprKind::UnaryPlus(e)
        | ExprKind::UnaryMinus(e)
        | ExprKind::Not(e)
        | ExprKind::Is(e, ..) => expressions(e, visit)?,
        ExprKind::Binary(_, a, b) | ExprKind::ScalarArray(_, a, b, _) => {
            expressions(a, visit)?;
            expressions(b, visit)?;
        }
        ExprKind::Array(args, _)
        | ExprKind::Call(_, args)
        | ExprKind::RoutineCall(_, args)
        | ExprKind::Exists(_, args)
        | ExprKind::Row(args)
        | ExprKind::AtZone(args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => {
            for arg in args {
                expressions(arg, visit)?;
            }
        }
        ExprKind::In(left, args, _) => {
            expressions(left, visit)?;
            for arg in args {
                expressions(arg, visit)?;
            }
        }
        ExprKind::Case(branches, other, test) => {
            if let Some(test) = test {
                expressions(test, visit)?;
            }
            for (a, b) in branches {
                expressions(a, visit)?;
                expressions(b, visit)?;
            }
            expressions(other, visit)?;
        }
        _ => {}
    }
    visit(expr)
}

fn nested(query: &mut Select, visit: &mut impl FnMut(&mut Select) -> Result<()>) -> Result<()> {
    fn derived(
        source: &mut Source,
        visit: &mut impl FnMut(&mut Select) -> Result<()>,
    ) -> Result<()> {
        match source {
            Source::Derived(q, _, crate::sql::parser::DerivedMode::Table, _) => visit(q),
            Source::Join(a, b, ..) => {
                derived(a, visit)?;
                derived(b, visit)
            }
            _ => Ok(()),
        }
    }
    for (_, arm) in &mut query.unions {
        visit(arm)?;
    }
    for select in &mut query.memberships {
        visit(select)?;
    }
    for source in &mut query.sources {
        derived(source, visit)?;
    }
    Ok(())
}

fn scopes(query: &mut Select, visit: &mut impl FnMut(&mut Select) -> Result<()>) -> Result<()> {
    visit(query)?;
    nested(query, &mut |q| scopes(q, visit))
}

fn sources(
    source: &mut Source,
    visit: &mut impl FnMut(&mut RelationName, &mut Option<String>) -> Result<()>,
) -> Result<()> {
    match source {
        Source::Sample(name, alias, ..)
        | Source::Table(name, alias)
        | Source::Only(name, alias) => visit(name, alias),
        Source::Join(a, b, _, _) => {
            sources(a, visit)?;
            sources(b, visit)
        }
        Source::Derived(_, _, crate::sql::parser::DerivedMode::Table, _) => Ok(()),
        Source::Using(..) | Source::Derived(..) | Source::Recursive(..) | Source::Working(_) => {
            Err(SqlError::new(
                "0A000",
                "stored views containing derived tables are not supported",
            ))
        }
        Source::TableFunction(..)
        | Source::PartitionOrdinal(..)
        | Source::Function(..)
        | Source::Series(..)
        | Source::Subscripts(..) => Err(SqlError::new(
            "0A000",
            "stored view table functions are not supported",
        )),
    }
}

fn source_expressions(
    source: &mut Source,
    visit: &mut impl FnMut(&mut Expr) -> Result<()>,
) -> Result<()> {
    if let Source::Sample(_, _, _, args) = source {
        for arg in args {
            expressions(arg, visit)?;
        }
    }
    if let Source::Join(a, b, on, _) = source {
        source_expressions(a, visit)?;
        source_expressions(b, visit)?;
        expressions(on, visit)?;
    }
    Ok(())
}

fn query_expressions(
    query: &mut Select,
    visit: &mut impl FnMut(&mut Expr) -> Result<()>,
) -> Result<()> {
    for item in &mut query.items {
        if let Item::Expr(expr, _) = item {
            expressions(expr, visit)?;
        } else {
            return Err(limit("unexpanded stored view wildcard"));
        }
    }
    for source in &mut query.sources {
        source_expressions(source, visit)?;
    }
    for expr in query
        .filter
        .iter_mut()
        .chain(query.group_by.iter_mut())
        .chain(query.limit.iter_mut())
        .chain(query.offset.iter_mut())
    {
        expressions(expr, visit)?;
    }
    for (expr, _) in &mut query.order {
        expressions(expr, visit)?;
    }
    Ok(())
}

// Scalar MIN/MAX over one relation has a fixed output descriptor.
fn extreme(query: &Select, catalog: &Catalog) -> bool {
    catalog.temporary.is_some()
        && query.group_by.is_empty()
        && matches!(query.items.as_slice(),[Item::Expr(Expr{kind:ExprKind::Call(name,args),..},_)] if matches!(name.as_str(),"min"|"max") && args.len()==1)
}

impl StoredQuery {
    pub(super) fn capture(
        query: Select,
        catalog: &Catalog,
        context: BindingContext,
    ) -> Result<Self> {
        Self::capture_inner(
            query,
            catalog,
            BindingContext {
                view_descriptors: true,
                ..context
            },
            false,
        )
    }
    pub(super) fn capture_materialized(
        query: Select,
        catalog: &Catalog,
        context: BindingContext,
    ) -> Result<Self> {
        Self::capture_inner(query, catalog, context, true)
    }
    fn capture_inner(
        mut query: Select,
        catalog: &Catalog,
        context: BindingContext,
        materialized: bool,
    ) -> Result<Self> {
        if !query.distinct_on.is_empty() {
            return Err(SqlError::new(
                "0A000",
                "DISTINCT ON in stored views is unsupported",
            ));
        }
        if query.exists_keys.is_some()
            || query.array_probe
            || query
                .items
                .iter()
                .any(|i| matches!(i, Item::ArraySelect(..)))
        {
            return Err(SqlError::new(
                "0A000",
                "EXISTS and ARRAY subqueries in stored views are not supported",
            ));
        }
        if query.having.is_some() {
            return Err(SqlError::new(
                "0A000",
                "view definitions with HAVING are not supported",
            ));
        }
        let mut context = context.with_enums(catalog.enum_types());
        context.routines = Some(&catalog.routines);
        let initial =
            prepare_select_with_parameters_with_context(query.clone(), catalog, &[], context)?;
        let is_extreme = extreme(&query, catalog);
        if !initial.aggregates.is_empty() && !is_extreme {
            return Err(SqlError::new(
                "0A000",
                "aggregation in stored views is not supported",
            ));
        }
        let columns = initial.describe();
        let types = initial
            .memberships
            .iter()
            .map(|q| q.projections.iter().map(|p| p.ty).collect())
            .collect::<Vec<_>>();
        let mut dependencies = BTreeMap::new();
        nested(&mut query, &mut |q| {
            let child = Self::capture(q.clone(), catalog, context)?;
            dependencies.extend(child.dependencies);
            *q = child.query;
            Ok(())
        })?;
        let context = BindingContext {
            membership_types: &types,
            ..context
        };
        // Output aliases resolve before source names in ORDER BY. Store that decision.
        for ((expr, _), (key, _)) in query.order.iter_mut().zip(&initial.order) {
            if let super::super::order::Key::Output(index) = key {
                expr.kind = ExprKind::Literal(Value::Integer(*index as i64 + 1), Type::Int4);
            }
        }
        let targets = super::super::regclass::resolve_select(
            &mut query,
            &catalog.relation_names(),
            context.search_path,
        )?;
        let mut all_columns = Vec::new();
        let mut qualifiers = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut originals = BTreeSet::new();
        for source in &query.sources {
            all_columns.extend(
                bind_source(
                    source.clone(),
                    catalog,
                    &mut qualifiers,
                    &mut aliases,
                    &mut originals,
                    0,
                    context,
                )?
                .columns,
            );
        }
        let system = if matches!(
            initial.plans.as_slice(),
            [SourcePlan {
                kind: SourceKind::Heap(..),
                ..
            }]
        ) {
            let column = heap::system_column(all_columns.first().and_then(|c| c.qualifier.clone()));
            all_columns.push(column);
            Some(all_columns.len() - 1)
        } else {
            None
        };
        let attribute = |index: usize, position| -> Result<Expr> {
            let column = &all_columns[index];
            let qualifier = column
                .qualifier
                .clone()
                .ok_or_else(|| limit("view attribute lacks source qualifier"))?;
            let ordinal = all_columns[..index]
                .iter()
                .filter(|c| c.qualifier == column.qualifier)
                .count();
            Ok(Expr {
                position,
                kind: ExprKind::Attribute(qualifier, ordinal, column.ty),
            })
        };
        let mut items = Vec::new();
        for item in query.items {
            match item {
                Item::Star(qualifier) => {
                    for (index, column) in all_columns.iter().enumerate() {
                        if system == Some(index) {
                            continue;
                        }
                        if qualifier
                            .as_ref()
                            .is_none_or(|q| column.qualifier.as_ref() == Some(q))
                        {
                            items.push(Item::Expr(attribute(index, 0)?, Some(column.name.clone())));
                        }
                    }
                }
                Item::RowNumber(..) | Item::Lag(..) => {
                    return Err(SqlError::new(
                        "0A000",
                        "window functions in views are not supported",
                    ));
                }
                Item::Subscripts(..) => {
                    return Err(SqlError::new(
                        "0A000",
                        "subscript queries in views are not supported",
                    ));
                }
                Item::Expr(..) | Item::ArraySelect(..) => items.push(item),
            }
        }
        query.items = items;
        let mut functions = BTreeSet::new();
        // Resolve unknown literal casts now, under the creation session's settings.
        query_expressions(&mut query, &mut |expr| {
            if matches!(
                expr.kind,
                ExprKind::Parameter(..) | ExprKind::InferredParameter(..) | ExprKind::Default
            ) {
                return Err(limit(
                    "parameters/defaults cannot be stored in view queries",
                ));
            }
            // The aggregate binder analyzed this node above. Its argument
            // has already been converted to an attribute by the traversal.
            if is_extreme
                && matches!(&expr.kind,ExprKind::Call(name,_) if matches!(name.as_str(),"max"|"min"))
            {
                return Ok(());
            }
            let bound = bind::bind_with_aliases(expr, &all_columns, &aliases, context)?;
            if let Kind::SqlCall(call, _) = &bound.kind {
                let d = &catalog.routines.definitions[&call.oid];
                if materialized
                    && matches!(expr.kind, ExprKind::RoutineCall(..))
                    && d.sql
                        .as_ref()
                        .is_some_and(|sig| sig.volatility == b'i' && sig.plpgsql)
                {
                    functions.insert(call.oid);
                    return Ok(());
                }
                return Err(SqlError::new(
                    "0A000",
                    "stored view dependencies on SQL functions are not supported",
                ));
            }
            if let Kind::Column(index) = bound.kind {
                if system == Some(index) {
                    expr.kind =
                        ExprKind::Column(all_columns[index].qualifier.clone(), "ctid".into());
                } else {
                    *expr = attribute(index, expr.position)?;
                }
            } else if let Kind::Literal(value) = bound.kind {
                expr.kind = ExprKind::Literal(value, bound.ty);
            }
            Ok(())
        })?;
        for (item, column) in query.items.iter_mut().zip(&columns) {
            let Item::Expr(_, alias) = item else {
                unreachable!()
            };
            *alias = Some(column.name.clone());
        }
        for source in &mut query.sources {
            sources(source, &mut |name, alias| {
                // Builtin pg_class has a fixed identity and no user relation dependency.
                if name.catalog_visible() && name.name == "pg_class" {
                    name.schema = Some("pg_catalog".into());
                    alias.get_or_insert_with(|| name.name.clone());
                    return Ok(());
                }
                if !context.search_path.public_visible(name.schema.as_deref())
                    || (!catalog.tables.contains_key(&name.name)
                        && !catalog.views.contains_key(&name.name))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "stored view sources require native public relations",
                    ));
                }
                let oid = catalog.relation_identity(name)?.oid;
                dependencies.insert(name.name.clone(), oid);
                if alias.is_none() {
                    *alias = Some(name.name.clone());
                }
                name.schema = Some("public".into());
                Ok(())
            })?;
        }
        for oid in targets {
            let name = catalog
                .relation_oids
                .iter()
                .find(|(_, id)| **id == oid)
                .map(|(name, _)| name)
                .ok_or_else(|| {
                    SqlError::new(
                        "0A000",
                        "stored view catalog dependencies are not supported",
                    )
                })?;
            dependencies.insert(name.clone(), oid);
        }
        let stored = Self {
            version: 1,
            security_invoker: false,
            check: None,
            query,
            dependencies,
            functions,
            columns,
        };
        let bytes = stored.encode()?;
        let recovered = Self::decode(&bytes)?;
        recovered.prepare(catalog, context)?;
        Ok(stored)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        let bytes =
            serde_json::to_vec(self).map_err(|_| limit("cannot encode stored view query"))?;
        if bytes.len() > MAX_QUERY_BYTES {
            return Err(limit("stored view query byte limit exceeded"));
        }
        Ok(bytes)
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_QUERY_BYTES {
            return Err(limit("stored view query byte limit exceeded"));
        }
        let stored: Self = serde_json::from_slice(bytes)
            .map_err(|_| limit("invalid stored view query encoding"))?;
        if stored.query.having.is_some() {
            return Err(limit("unsupported grouped view definition"));
        }
        if stored.version != 1 {
            return Err(limit("unsupported stored view query version"));
        }
        Ok(stored)
    }

    pub(super) fn columns(&self) -> &[Column] {
        &self.columns
    }

    // Only identity projections can reuse the base table's assignment and
    // conflict namespaces without translating individual column references.
    pub(super) fn insert_target(&self, catalog: &Catalog) -> Result<Option<RelationName>> {
        let query = self.resolved_query(catalog)?;
        let [Source::Table(name, Some(alias))] = query.sources.as_slice() else {
            return Ok(None);
        };
        let Some(table) = catalog.tables.get(&name.name) else {
            return Ok(None);
        };
        if query.distinct
            || !query.distinct_on.is_empty()
            || !query.unions.is_empty()
            || query.filter.is_some()
            || !query.memberships.is_empty()
            || !query.group_by.is_empty()
            || query.having.is_some()
            || query.limit.is_some()
            || query.offset.is_some()
            || !query.order.is_empty()
            || query.items.len() != table.columns.len()
            || self.columns.len() != query.items.len()
        {
            return Ok(None);
        }
        for (i, item) in query.items.iter().enumerate() {
            let Item::Expr(
                Expr {
                    kind: ExprKind::Attribute(q, slot, ty),
                    ..
                },
                _,
            ) = item
            else {
                return Ok(None);
            };
            if q != alias
                || *slot != i
                || *ty != table.columns[i].ty
                || self.columns[i].name != table.columns[i].name
            {
                return Ok(None);
            }
        }
        Ok(Some(name.clone()))
    }

    pub(super) fn set_column_names(&mut self, names: &[String]) -> Result<()> {
        if names.len() > self.columns.len() {
            return Err(SqlError::new(
                "42601",
                "CREATE VIEW specifies more column names than columns",
            ));
        }
        for (index, name) in names.iter().enumerate() {
            self.columns[index].name.clone_from(name);
            let Item::Expr(_, alias) = &mut self.query.items[index] else {
                return Err(limit("unexpanded view output"));
            };
            *alias = Some(name.clone());
        }
        Ok(())
    }

    pub(super) fn uses_function(&self, oid: u32) -> bool {
        self.functions.contains(&oid)
    }
    pub(super) fn depends_on(&self, oid: u32) -> bool {
        self.dependencies.values().any(|id| *id == oid)
    }

    pub(super) fn dependency_oids(&self) -> impl Iterator<Item = u32> + '_ {
        self.dependencies.values().copied()
    }

    pub(super) fn prepare<'a>(
        &self,
        catalog: &'a Catalog,
        context: BindingContext,
    ) -> Result<PreparedSelect<'a>> {
        if self
            .functions
            .iter()
            .any(|id| !catalog.routines.definitions.contains_key(id))
        {
            return Err(limit("stored function dependency changed"));
        }
        if !context.view_descriptors {
            self.validate_source_graph(catalog)?;
        }
        let query = self.resolved_query(catalog)?;
        let plan = prepare_select_with_parameters_with_context(query, catalog, &[], context)?;
        if !plan.aggregates.is_empty() && !extreme(&self.query, catalog) {
            return Err(limit("invalid stored aggregate view"));
        }
        let columns = plan.describe();
        if columns.len() != self.columns.len()
            || columns
                .iter()
                .zip(&self.columns)
                .any(|(a, b)| a.name != b.name || a.ty != b.ty)
        {
            return Err(limit("stored view result descriptor changed"));
        }
        Ok(plan)
    }

    fn validate_source_graph(&self, catalog: &Catalog) -> Result<()> {
        fn enqueue(
            mut query: Select,
            path: &[String],
            pending: &mut Vec<(String, Vec<String>)>,
        ) -> Result<()> {
            scopes(&mut query, &mut |query| {
                for source in &mut query.sources {
                    sources(source, &mut |name, _| {
                        pending.push((name.name.clone(), path.to_vec()));
                        Ok(())
                    })?;
                }
                Ok(())
            })
        }
        let mut pending = Vec::new();
        enqueue(self.resolved_query(catalog)?, &[], &mut pending)?;
        let mut visited = 0;
        while let Some((name, mut path)) = pending.pop() {
            let Some(definition) = catalog.views.get(&name) else {
                continue;
            };
            visited += 1;
            if path.len() >= 16 || visited > 128 {
                return Err(limit("view source expansion limit exceeded"));
            }
            if path.contains(&name) {
                return Err(SqlError::new(
                    "42P17",
                    format!("infinite recursion detected in rules for relation \"{name}\""),
                ));
            }
            path.push(name);
            let stored = Self::decode(definition.as_bytes())?;
            enqueue(stored.resolved_query(catalog)?, &path, &mut pending)?;
        }
        Ok(())
    }

    pub(super) fn resolved_query(&self, catalog: &Catalog) -> Result<Select> {
        if self.version != 1 {
            return Err(limit("unsupported stored view query version"));
        }
        let mut query = self.query.clone();
        let mut names = BTreeMap::new();
        let mut used_dependencies = BTreeSet::new();
        for (original, oid) in &self.dependencies {
            let current = catalog
                .relation_oids
                .iter()
                .find(|(_, id)| **id == *oid)
                .map(|(name, _)| name.clone())
                .ok_or_else(|| limit("stored view source identity no longer exists"))?;
            names.insert(original.clone(), current);
        }
        scopes(&mut query, &mut |query| {
            for source in &mut query.sources {
                sources(source, &mut |name, alias| {
                    if name.schema.as_deref() == Some("pg_catalog")
                        && name.name == "pg_class"
                        && alias.is_some()
                    {
                        return Ok(());
                    }
                    if name.schema.as_deref() != Some("public") || alias.is_none() {
                        return Err(limit("unresolved stored view source"));
                    }
                    used_dependencies.insert(name.name.clone());
                    name.name = names
                        .get(&name.name)
                        .cloned()
                        .ok_or_else(|| limit("stored view source lacks dependency"))?;
                    if catalog.tables.contains_key(&name.name)
                        == catalog.views.contains_key(&name.name)
                    {
                        return Err(limit(
                            "stored view source must identify exactly one relation",
                        ));
                    }
                    Ok(())
                })?;
            }
            query_expressions(query, &mut |expr| {
                if let ExprKind::Literal(value, ty) = &expr.kind {
                    if let Value::Relation(oid) = value {
                        for (name, id) in &self.dependencies {
                            if id == oid {
                                used_dependencies.insert(name.clone());
                            }
                        }
                    }
                    let valid = if *ty == Type::Unknown {
                        matches!(value, Value::Null)
                            || matches!(value, Value::Text(text) if !text.contains('\0'))
                    } else {
                        stored_value_valid(value, *ty) && catalog.enum_type_valid(*ty)
                    };
                    if !valid
                        || matches!(value, Value::Enum(v) if !super::super::enums::valid_value(v, catalog.enum_types()))
                    {
                        return Err(limit("invalid typed literal in stored view query"));
                    }
                }
                if matches!(&expr.kind,ExprKind::Column(Some(_),name) if name=="ctid") {
                    return Ok(());
                }
                if matches!(
                    expr.kind,
                    ExprKind::Column(..)
                        | ExprKind::Parameter(..)
                        | ExprKind::InferredParameter(..)
                        | ExprKind::Default
                ) {
                    return Err(limit("unresolved expression in stored view query"));
                }
                Ok(())
            })?;
            Ok(())
        })?;
        if used_dependencies.len() != self.dependencies.len() {
            return Err(limit("unused stored view dependency"));
        }
        Ok(query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};
    fn capture(sql: &str, catalog: &Catalog) -> StoredQuery {
        let Statement::Select(query) = parser::parse_with_enums(sql, catalog.enum_types()).unwrap()
        else {
            panic!()
        };
        StoredQuery::capture(query, catalog, BindingContext::default()).unwrap()
    }

    #[test]
    #[ignore = "requires live PostgreSQL fixture from make test-view-queries"]
    fn captured_query_matches_reference_after_serialization() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            setup: Vec<String>,
            query: String,
            rows: Vec<Vec<Option<String>>>,
            columns: Vec<String>,
        }
        let path = std::env::var("SQUEAL_VIEW_QUERY_FIXTURE").unwrap();
        let fixture: Fixture = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut catalog = Catalog::default();
        for sql in fixture.setup {
            run(&sql, &mut catalog).unwrap();
        }
        let stored = capture(&fixture.query, &catalog);
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        let output = recovered
            .prepare(&catalog, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(
            output
                .columns
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>(),
            fixture.columns
        );
        let mut actual: Vec<Vec<Option<String>>> = output
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|value| value.wire_with_context(EvaluationContext::default()))
                    .collect()
            })
            .collect();
        let mut expected = fixture.rows;
        actual.sort();
        expected.sort();
        assert_eq!(actual, expected);
    }
    #[test]
    fn serialized_queries_keep_identity_attributes_and_output_names() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int,label text)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (1,'first')", &mut catalog).unwrap();
        let stored = capture(
            "SELECT * FROM items WHERE id=ANY(ARRAY[1,2]) ORDER BY id",
            &catalog,
        );
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        run("INSERT INTO items VALUES (2,'second')", &mut catalog).unwrap();
        // Model a catalog rename while retaining the relation and attribute identities.
        let mut table = catalog.tables.remove("items").unwrap();
        table.columns[0].name = "renamed_id".into();
        catalog.tables.insert("renamed".into(), table);
        let oid = catalog.relation_oids.remove("items").unwrap();
        catalog.relation_oids.insert("renamed".into(), oid);
        run("CREATE TABLE items (id int,label text)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (99,'replacement')", &mut catalog).unwrap();
        let plan = recovered
            .prepare(&catalog, BindingContext::default())
            .unwrap();
        assert_eq!(plan.describe()[0].name, "id");
        assert_eq!(
            plan.execute().unwrap().rows,
            [
                vec![Value::Integer(1), Value::Text("first".into())],
                vec![Value::Integer(2), Value::Text("second".into())]
            ]
        );
        catalog.tables.get_mut("renamed").unwrap().columns[0].ty = Type::Int8;
        assert_eq!(
            recovered
                .prepare(&catalog, BindingContext::default())
                .err()
                .unwrap()
                .code,
            "0A000"
        );
        catalog.relation_oids.remove("renamed");
        assert!(
            recovered
                .prepare(&catalog, BindingContext::default())
                .is_err()
        );
    }
    #[test]
    fn capture_uses_registered_types_and_validates_enum_literals() {
        let mut catalog = Catalog::default();
        run("CREATE TYPE mood AS ENUM ('happy')", &mut catalog).unwrap();
        let stored = capture("SELECT 'happy'::mood AS mood", &catalog);
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        assert!(
            recovered
                .prepare(&catalog, BindingContext::default())
                .unwrap()
                .execute()
                .is_ok()
        );
        let mut bad = recovered;
        query_expressions(&mut bad.query, &mut |expr| {
            if let ExprKind::Literal(Value::Enum(value), _) = &mut expr.kind {
                value.label = "not_registered".into();
            }
            Ok(())
        })
        .unwrap();
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
    }

    #[test]
    fn output_alias_ordering_keeps_its_original_resolution() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int, kept int)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (2,1),(1,2)", &mut catalog).unwrap();
        let stored = capture("SELECT id AS kept FROM items ORDER BY kept", &catalog);
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        assert_eq!(
            recovered
                .prepare(&catalog, BindingContext::default())
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            [vec![Value::Integer(1)], vec![Value::Integer(2)]]
        );
    }

    #[test]
    fn literal_timestamp_input_uses_creation_timezone() {
        let catalog = Catalog::default();
        let Statement::Select(query) =
            parser::parse("SELECT '2026-12-21 12:00:00'::timestamptz AS created").unwrap()
        else {
            panic!()
        };
        let creation = BindingContext {
            timezone: crate::sql::timezone::TimeZone::LosAngeles,
            ..BindingContext::default()
        };
        let expected =
            prepare_select_with_parameters_with_context(query.clone(), &catalog, &[], creation)
                .unwrap()
                .execute()
                .unwrap()
                .rows;
        let utc = prepare_select_with_parameters_with_context(
            query.clone(),
            &catalog,
            &[],
            BindingContext::default(),
        )
        .unwrap()
        .execute()
        .unwrap()
        .rows;
        assert_ne!(expected, utc);
        let stored = StoredQuery::capture(query, &catalog, creation).unwrap();
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        assert_eq!(
            recovered
                .prepare(&catalog, BindingContext::default())
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            expected
        );
    }

    #[test]
    fn wildcard_columns_are_frozen_when_base_columns_are_appended() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (1)", &mut catalog).unwrap();
        let stored = capture("SELECT * FROM items", &catalog);
        // Model a descriptor extension; SQL ALTER ADD COLUMN is a separate feature.
        let table = catalog.tables.get_mut("items").unwrap();
        table.columns.push(Column {
            qualifier: None,
            name: "later".into(),
            ty: Type::Int4,
        });
        table.rows = vec![vec![Value::Integer(1), Value::Integer(2)]].into();
        let recovered = StoredQuery::decode(&stored.encode().unwrap()).unwrap();
        let output = recovered
            .prepare(&catalog, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(output.columns.len(), 1);
        assert_eq!(output.rows, [vec![Value::Integer(1)]]);
    }

    #[test]
    fn stored_attributes_reject_missing_or_incompatible_columns() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int)", &mut catalog).unwrap();
        let stored = capture("SELECT id FROM items", &catalog);
        for kind in [
            ExprKind::Attribute("items".into(), 1, Type::Int4),
            ExprKind::Attribute("missing".into(), 0, Type::Int4),
            ExprKind::Attribute("items".into(), 0, Type::Int8),
            ExprKind::Column(None, "id".into()),
            ExprKind::Parameter(1, None),
        ] {
            let mut bad = stored.clone();
            let Item::Expr(expr, _) = &mut bad.query.items[0] else {
                panic!()
            };
            expr.kind = kind;
            let recovered = StoredQuery::decode(&bad.encode().unwrap()).unwrap();
            assert!(
                recovered
                    .prepare(&catalog, BindingContext::default())
                    .is_err()
            );
        }
        let mut bad = stored.clone();
        bad.dependencies.clear();
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
        run("CREATE TABLE unrelated (id int)", &mut catalog).unwrap();
        let mut bad = stored.clone();
        bad.dependencies
            .insert("unrelated".into(), catalog.relation_oids["unrelated"]);
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
        let mut bad = stored;
        bad.version = 2;
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
    }

    #[test]
    fn malformed_query_metadata_and_unresolved_nodes_fail_closed() {
        let catalog = Catalog::default();
        let stored = capture("SELECT ARRAY[1,NULL,3] AS values", &catalog);
        let mut json = serde_json::to_value(&stored).unwrap();
        json["version"] = 2.into();
        assert!(StoredQuery::decode(&serde_json::to_vec(&json).unwrap()).is_err());
        let mut bad = stored.clone();
        bad.columns[0].ty = Type::Text;
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
        bad = stored.clone();
        bad.query.items = vec![Item::Star(None)];
        assert!(bad.prepare(&catalog, BindingContext::default()).is_err());
        assert!(StoredQuery::decode(&vec![b' '; MAX_QUERY_BYTES + 1]).is_err());
        for (value, ty) in [
            (Value::Text("not an integer".into()), Type::Int4),
            (Value::Integer(i64::MAX), Type::Int4),
            (Value::Text("nul\0text".into()), Type::Text),
            (Value::Bool(true), Type::Unknown),
        ] {
            let mut bad = capture("SELECT 1 AS value", &catalog);
            let Item::Expr(expr, _) = &mut bad.query.items[0] else {
                panic!()
            };
            expr.kind = ExprKind::Literal(value, ty);
            bad.columns[0].ty = ty;
            let recovered = StoredQuery::decode(&bad.encode().unwrap()).unwrap();
            assert!(
                recovered
                    .prepare(&catalog, BindingContext::default())
                    .is_err()
            );
        }
    }
}
