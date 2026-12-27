use super::super::parser::ExprKind;
use super::*;

const MAX_STEPS: usize = 64;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredDefault {
    value: Value,
    ty: Type,
    steps: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Nextval,
    TransactionTimestamp,
    RandomUuid,
}

impl<'de> serde::Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let source = String::deserialize(deserializer)?;
        match source.as_str() {
            "nextval" => Ok(Self::Nextval),
            "transaction_timestamp" => Ok(Self::TransactionTimestamp),
            "random_uuid" => Ok(Self::RandomUuid),
            _ => Err(serde::de::Error::custom("invalid stored default source")),
        }
    }
}

impl<'de> serde::Deserialize<'de> for StoredDefault {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Stored {
            value: Value,
            ty: Type,
            steps: Vec<Step>,
            source: Option<Source>,
            sequence_id: Option<u64>,
        }
        let stored = Stored::deserialize(deserializer)?;
        if matches!(stored.source, Some(Source::Nextval)) != stored.sequence_id.is_some() {
            return Err(serde::de::Error::custom("invalid stored sequence default"));
        }
        Ok(Self {
            value: stored.value,
            ty: stored.ty,
            steps: stored.steps,
            source: stored.source,
            sequence_id: stored.sequence_id,
        })
    }
}

impl PartialEq for StoredDefault {
    fn eq(&self, other: &Self) -> bool {
        self.ty == other.ty
            && self.source == other.source
            && self.sequence_id == other.sequence_id
            && self.steps == other.steps
            && match (&self.value, &other.value) {
                // SQL equality deliberately ignores JSONB numeric scale and float
                // sign/payload bits; schema identity must retain stored output.
                (Value::Jsonb(left), Value::Jsonb(right)) => {
                    super::super::jsonb::output(left) == super::super::jsonb::output(right)
                }
                (Value::Float4(left), Value::Float4(right)) => left.bits() == right.bits(),
                (Value::Float8(left), Value::Float8(right)) => left.bits() == right.bits(),
                (Value::Halfvec(left), Value::Halfvec(right)) => left.encode() == right.encode(),
                (Value::Vector(left), Value::Vector(right)) => left.encode() == right.encode(),
                (Value::Numeric(left), Value::Numeric(right)) => left.output() == right.output(),
                _ => self.value == other.value,
            }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
enum Step {
    Cast { target: Type, explicit: bool },
    Plus,
    Minus,
}

fn supported_type(ty: Type) -> bool {
    ty.valid_numeric_modifier()
        && !matches!(
            ty,
            Type::Unknown
                | Type::PgNodeTree
                | Type::Cstring
                | Type::AnyArray
                | Type::AnyRange
                | Type::Any
                | Type::AnyEnum
        )
        && !matches!(ty, Type::Varchar(Some(n)) if n == 0 || n > super::super::varchar::MAX_LENGTH)
        && !matches!(ty, Type::Array(super::super::array::Element::Varchar(Some(n))) if n == 0 || n > super::super::varchar::MAX_LENGTH)
        && !matches!(ty, Type::Timestamp(Some(n)) | Type::Timestamptz(Some(n)) if n > 6)
}

pub(super) fn stable_cast(source: Type, target: Type) -> bool {
    // pg_proc.dat marks these I/O routines stable in PostgreSQL 18.7.
    // Direct date/timestamp and array element coercions do not invoke them.
    let string = |ty| matches!(ty, Type::Text | Type::Varchar(_) | Type::Name);
    let stable_io = |ty| {
        matches!(
            ty,
            Type::Date | Type::Timestamp(_) | Type::Timestamptz(_) | Type::Regproc | Type::Array(_)
        )
    };
    (string(source) && stable_io(target))
        || (stable_io(source) && string(target))
        || is_timezone_comparison(source, target)
}

fn cast(bound: Bound, target: Type, explicit: bool) -> Result<Bound> {
    cast_with_context(bound, target, explicit, BindingContext::default())
}

fn cast_with_context(
    bound: Bound,
    target: Type,
    explicit: bool,
    context: BindingContext,
) -> Result<Bound> {
    if !supported_type(target) {
        return Err(SqlError::new("0A000", "default cast type is not supported"));
    }
    // Unknown constants undergo input conversion during CREATE, but typmod
    // coercion is an expression evaluated only when the default is used.
    let bound = if bound.ty == Type::Unknown {
        bind::coerce_mode_with_context(bound, target.base_type(), explicit, context)?
    } else {
        bound
    };
    bind::coerce_mode_with_context(bound, target, explicit, context)
}

fn unary(bound: Bound, negative: bool, position: usize) -> Result<Bound> {
    let probe = Expr {
        position,
        kind: ExprKind::Literal(Value::Null, bound.ty),
    };
    let probe = Expr {
        position,
        kind: if negative {
            ExprKind::UnaryMinus(Box::new(probe))
        } else {
            ExprKind::UnaryPlus(Box::new(probe))
        },
    };
    let checked = bind::bind(&probe, &[])?;
    let bound = if bound.ty == Type::Unknown {
        cast(bound, checked.ty, false)?
    } else {
        bound
    };
    Ok(Bound {
        ty: checked.ty,
        label: "?column?".into(),
        kind: if negative {
            Kind::UnaryMinus(Box::new(bound))
        } else {
            Kind::UnaryPlus(Box::new(bound))
        },
    })
}

fn normalize(expr: &Expr, depth: usize, context: BindingContext) -> Result<Bound> {
    if depth > MAX_STEPS {
        return Err(limit("column default expression limit exceeded"));
    }
    match &expr.kind {
        ExprKind::Default => {
            Err(SqlError::new("42601", "DEFAULT is not allowed in this context").at(expr.position))
        }
        ExprKind::Literal(..) | ExprKind::CurrentTimestamp(_) => {
            bind::bind_with_context(expr, &[], context)
        }
        ExprKind::Call(name, _)
            if matches!(super::super::functions::named(name), Some(super::super::functions::Function::Now | super::super::functions::Function::GenRandomUuid | super::super::functions::Function::UuidV4)) =>
        {
            bind::bind_with_context(expr, &[], context)
        }
        ExprKind::Cast(_, Type::Regclass, ..) => Err(SqlError::new(
            "0A000",
            "regclass-valued defaults require relation dependency support",
        )),
        ExprKind::Cast(inner, target, ..) => cast_with_context(
            normalize(inner, depth + 1, context)?,
            *target,
            true,
            context,
        ),
        ExprKind::UnaryPlus(inner) => {
            unary(normalize(inner, depth + 1, context)?, false, expr.position)
        }
        ExprKind::UnaryMinus(inner) => {
            unary(normalize(inner, depth + 1, context)?, true, expr.position)
        }
        _ => Err(SqlError::new(
            "0A000",
            "only literal, transaction-clock and random UUID defaults with casts and unary signs are supported",
        )
        .at(expr.position)),
    }
}

impl StoredDefault {
    pub(super) fn validate_copy_planning(&self, context: EvaluationContext) -> Result<()> {
        if self.sequence_id.is_some() {
            return Err(SqlError::new(
                "0A000",
                "COPY omitting sequence-backed defaults is not supported",
            ));
        }
        if matches!(
            self.source,
            Some(Source::TransactionTimestamp | Source::RandomUuid)
        ) {
            return Ok(());
        }
        let mut value = self.value.clone();
        let mut ty = self.ty;
        for step in &self.steps {
            let bound = Bound {
                kind: Kind::Literal(value),
                ty,
                label: "?column?".into(),
            };
            let bound = match step {
                Step::Cast { target, explicit } => {
                    if stable_cast(ty, *target) {
                        return Ok(());
                    }
                    cast(bound, *target, *explicit)?
                }
                Step::Plus => unary(bound, false, 1)?,
                Step::Minus => unary(bound, true, 1)?,
            };
            ty = bound.ty;
            value = bind::evaluate(&bound, &[], &[], context)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn new(expr: &Expr, column: &Column) -> Result<Self> {
        let context = BindingContext::default();
        let bound = normalize(expr, 0, context)?;
        Self::from_bound(bound, column, expr.position, context)
    }

    pub(super) fn new_with_catalog(
        expr: &Expr,
        column: &Column,
        catalog: &Catalog,
        context: BindingContext,
    ) -> Result<Self> {
        let mut context = context.with_enums(catalog.enum_types());
        context.routines = Some(catalog.routine_registry());
        if column.ty == Type::Regclass {
            return Err(SqlError::new(
                "0A000",
                "regclass-valued defaults require relation dependency support",
            ));
        }
        if let ExprKind::Call(name, _) = &expr.kind {
            if super::super::sequence::call::function(name)
                == Some(super::super::sequence::call::Operation::Next)
            {
                let select = Select {
                    distinct: false,
                    items: vec![Item::Expr(expr.clone(), None)],
                    sources: vec![],
                    filter: None,
                    order: vec![],
                    limit: None,
                    offset: None,
                };
                let call = super::super::sequence::call::Call::prepare(
                    &select,
                    catalog,
                    context.search_path,
                )?
                .ok_or_else(|| SqlError::new("XX000", "default sequence call disappeared"))?;
                let kind = if call.null {
                    Kind::Literal(Value::Null)
                } else {
                    Kind::Nextval(call.identity.ok_or_else(|| {
                        SqlError::new("XX000", "default sequence identity missing")
                    })?)
                };
                return Self::from_bound(
                    Bound {
                        kind,
                        ty: Type::Int8,
                        label: "nextval".into(),
                    },
                    column,
                    expr.position,
                    context,
                );
            }
        }
        Self::from_bound(normalize(expr, 0, context)?, column, expr.position, context)
    }

    fn from_bound(
        bound: Bound,
        column: &Column,
        position: usize,
        context: BindingContext,
    ) -> Result<Self> {
        write::validate_assignment(&bound, column, position).map_err(|mut error| {
            if error.code == "42804" {
                error.message = format!(
                    "column \"{}\" is of type {} but default expression is of type {}",
                    column.name,
                    column.ty.display_name(),
                    bound.ty.display_name()
                );
            }
            error
        })?;
        let mut bound = cast_with_context(bound, column.ty, false, context)?;
        let mut steps = Vec::new();
        loop {
            if steps.len() > MAX_STEPS {
                return Err(limit("column default expression limit exceeded"));
            }
            match bound.kind {
                Kind::Literal(value) => {
                    steps.reverse();
                    return Ok(Self {
                        value,
                        ty: bound.ty,
                        steps,
                        source: None,
                        sequence_id: None,
                    });
                }
                Kind::Nextval(id) => {
                    steps.reverse();
                    return Ok(Self {
                        value: Value::Null,
                        ty: Type::Int8,
                        steps,
                        source: Some(Source::Nextval),
                        sequence_id: Some(id),
                    });
                }
                Kind::RandomUuid(_) => {
                    steps.reverse();
                    return Ok(Self {
                        value: Value::Null,
                        ty: Type::Uuid,
                        steps,
                        source: Some(Source::RandomUuid),
                        sequence_id: None,
                    });
                }
                Kind::TransactionTimestamp(precision) => {
                    steps.reverse();
                    return Ok(Self {
                        value: Value::Null,
                        ty: Type::Timestamptz(precision),
                        steps,
                        source: Some(Source::TransactionTimestamp),
                        sequence_id: None,
                    });
                }
                Kind::Cast(inner, explicit) => {
                    steps.push(Step::Cast {
                        target: bound.ty,
                        explicit,
                    });
                    bound = *inner;
                }
                Kind::UnaryPlus(inner) => {
                    steps.push(Step::Plus);
                    bound = *inner;
                }
                Kind::UnaryMinus(inner) => {
                    steps.push(Step::Minus);
                    bound = *inner;
                }
                _ => return Err(SqlError::new("XX000", "invalid normalized column default")),
            }
        }
    }

    pub(super) fn bound(&self, target: Type) -> Result<Bound> {
        let invalid = || limit("invalid stored column default");
        if self.ty == Type::Regclass
            || target == Type::Regclass
            || self.steps.iter().any(|step| {
                matches!(
                    step,
                    Step::Cast {
                        target: Type::Regclass,
                        ..
                    }
                )
            })
            || !supported_type(self.ty)
            || !stored_value_valid(&self.value, self.ty)
            || self.steps.len() > MAX_STEPS
        {
            return Err(invalid());
        }
        let kind = match (&self.source, self.sequence_id) {
            (None, None) => Kind::Literal(self.value.clone()),
            (Some(Source::Nextval), Some(id))
                if id > 0 && self.ty == Type::Int8 && self.value == Value::Null =>
            {
                Kind::Nextval(id)
            }
            (Some(Source::RandomUuid), None)
                if self.value == Value::Null && self.ty == Type::Uuid =>
            {
                Kind::RandomUuid(super::super::functions::Function::GenRandomUuid)
            }
            (Some(Source::TransactionTimestamp), None) if self.value == Value::Null => {
                let Type::Timestamptz(precision) = self.ty else {
                    return Err(invalid());
                };
                Kind::TransactionTimestamp(precision)
            }
            _ => return Err(invalid()),
        };
        if self
            .sequence_id
            .is_some_and(|id| id == 0 || self.ty != Type::Int8 || self.value != Value::Null)
        {
            return Err(limit("invalid stored sequence default"));
        }
        let mut bound = Bound {
            kind,
            ty: self.ty,
            label: "?column?".into(),
        };
        for step in &self.steps {
            bound = match step {
                Step::Cast { target, explicit } => cast(bound, *target, *explicit),
                Step::Plus => unary(bound, false, 1),
                Step::Minus => unary(bound, true, 1),
            }
            .map_err(|_| invalid())?;
        }
        if bound.ty != target {
            return Err(invalid());
        }
        Ok(bound)
    }

    pub(super) fn validate_enums(&self, registry: &super::super::enums::Registry) -> Result<()> {
        let valid_type = |ty| match ty {
            Type::Enum(oid) => registry.definition(oid).is_some(),
            Type::Hstore(oid) => registry.hstore_oid() == Some(oid),
            Type::Halfvec(identity) => identity.registered(registry),
            Type::Vector(identity) => identity.registered(registry),
            _ => true,
        };
        if !valid_type(self.ty)
            || matches!(&self.value,Value::Enum(v) if !super::super::enums::valid_value(v,registry))
            || self
                .steps
                .iter()
                .any(|step| matches!(step,Step::Cast{target,..} if !valid_type(*target)))
        {
            return Err(limit("invalid stored enum default"));
        }
        Ok(())
    }
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.value.bytes()
            + self.steps.len() * std::mem::size_of::<Step>()
            + 128
    }

    pub(super) fn sequence_id(&self) -> Option<u64> {
        self.sequence_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    #[test]
    fn sequence_default_metadata_keeps_dependencies_in_snapshots() {
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE generated", &mut catalog).unwrap();
        run("CREATE TABLE generated_rows (id int DEFAULT nextval('generated'), literal int DEFAULT 2)",&mut catalog).unwrap();
        catalog.validate().unwrap();
        let Statement::Select(select) = parser::parse("SELECT * FROM generated_rows").unwrap()
        else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        snapshot.catalog().validate().unwrap();
        assert!(
            catalog
                .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
                .is_err()
        );
        let encoded = serde_json::to_value(&catalog).unwrap();
        assert_eq!(
            encoded["tables"]["generated_rows"]["defaults"]["0"]["source"],
            "nextval"
        );
        assert!(
            encoded["tables"]["generated_rows"]["defaults"]["1"]
                .get("source")
                .is_none()
        );
        for field in ["source", "sequence_id"] {
            let mut corrupt = encoded.clone();
            corrupt["tables"]["generated_rows"]["defaults"]["0"]
                .as_object_mut()
                .unwrap()
                .remove(field);
            assert!(serde_json::from_value::<Catalog>(corrupt).is_err());
        }
        let mut corrupt = encoded;
        corrupt["tables"]["generated_rows"]["defaults"]["0"]["sequence_id"] =
            serde_json::json!(999);
        assert!(
            serde_json::from_value::<Catalog>(corrupt)
                .unwrap()
                .validate()
                .is_err()
        );
    }

    #[test]
    fn defaults_preserve_input_and_deferred_coercion_timing() {
        let mut catalog = Catalog::default();
        assert_eq!(
            run("CREATE TABLE bad (v int DEFAULT 'bad')", &mut catalog)
                .err()
                .unwrap()
                .code,
            "22P02"
        );
        assert!(!catalog.tables.contains_key("bad"));
        for (name, ty, expr, code) in [
            ("strings", "varchar(2)", "'long'", "22001"),
            ("arrays", "varchar(2)[]", "'{long}'", "22001"),
            ("narrow", "int2", "40000::int2", "22003"),
        ] {
            run(
                &format!("CREATE TABLE {name} (v {ty} DEFAULT {expr})"),
                &mut catalog,
            )
            .unwrap();
            catalog.validate().unwrap();
            let encoded = serde_json::to_vec(&catalog).unwrap();
            catalog = serde_json::from_slice(&encoded).unwrap();
            catalog.validate().unwrap();
            run(&format!("INSERT INTO {name} VALUES (NULL)"), &mut catalog).unwrap();
            assert_eq!(
                run(&format!("INSERT INTO {name} DEFAULT VALUES"), &mut catalog)
                    .err()
                    .unwrap()
                    .code,
                code
            );
            assert_eq!(&*catalog.tables[name].rows, &[vec![Value::Null]]);
        }
        run(
            "CREATE TABLE truncated (v varchar(2) DEFAULT 'long'::varchar(2))",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO truncated DEFAULT VALUES", &mut catalog).unwrap();
        assert_eq!(
            catalog.tables["truncated"].rows.to_vec(),
            vec![vec![Value::Text("lo".into())]]
        );
    }

    #[test]
    fn defaults_apply_to_omitted_columns_and_copy_and_detect_stale_schema() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE values_test (id int DEFAULT -7 NOT NULL, label text DEFAULT 'seed', doc jsonb DEFAULT '{\"b\":2,\"a\":1}'::jsonb, ids int[] DEFAULT '{1,NULL,3}'::int[])", &mut catalog).unwrap();
        run(
            "INSERT INTO values_test (label) VALUES ('first'), (DEFAULT)",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(catalog.tables["values_test"].rows[0][0], Value::Integer(-7));
        assert_eq!(
            catalog.tables["values_test"].rows[1][1],
            Value::Text("seed".into())
        );
        let name = RelationName::new(None, "values_test".into());
        let plan = prepare_insert(name, Some(vec!["label".into()]), vec![], &catalog, &[]).unwrap();
        plan.clone()
            .with_copy_rows(vec![vec![Some("copy".into())]], &catalog)
            .unwrap()
            .execute_with_parameters(&mut catalog, &[])
            .unwrap();
        assert_eq!(catalog.tables["values_test"].rows[2][0], Value::Integer(-7));
        let Statement::Create(_, definitions, _) =
            parser::parse("CREATE TABLE replacement (id int DEFAULT -8)").unwrap()
        else {
            panic!()
        };
        let expr = definitions[0].3.as_ref().unwrap();
        let table = catalog.tables.get_mut("values_test").unwrap();
        table
            .defaults
            .insert(0, StoredDefault::new(expr, &table.columns[0]).unwrap());
        assert_eq!(plan.validate_schema(&catalog).unwrap_err().code, "0A000");
    }

    #[test]
    fn default_metadata_is_bounded_and_snapshot_accounted() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE values_test (v text DEFAULT 'payload')",
            &mut catalog,
        )
        .unwrap();
        let Statement::Select(select) = parser::parse("SELECT * FROM values_test").unwrap() else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        let bytes = snapshot.payload_bytes();
        assert!(catalog.snapshot_for_select(&select, bytes - 1).is_err());
        let default = catalog
            .tables
            .get_mut("values_test")
            .unwrap()
            .defaults
            .get_mut(&0)
            .unwrap();
        default.steps = vec![Step::Plus; 65];
        assert!(catalog.validate().is_err());
        for sql in [
            "CREATE TABLE unsupported (v int DEFAULT (1 + 2))",
            "CREATE TABLE unsupported (v int DEFAULT currval('seq'))",
        ] {
            assert_eq!(
                run(sql, &mut Catalog::default()).err().unwrap().code,
                "0A000",
                "{sql}"
            );
        }
    }

    #[test]
    fn default_syntax_copy_start_and_representation_identity() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE values_test (id int DEFAULT 3, label varchar(2) DEFAULT 'long')",
            &mut catalog,
        )
        .unwrap();
        run(
            "INSERT INTO values_test VALUES ((DEFAULT), NULL)",
            &mut catalog,
        )
        .unwrap();
        for sql in [
            "INSERT INTO values_test (id) DEFAULT VALUES",
            "SELECT DEFAULT",
            "SELECT DEFAULT::int",
            "INSERT INTO values_test VALUES (COALESCE(DEFAULT, 1), NULL)",
            "INSERT INTO values_test VALUES (DEFAULT::int, NULL)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42601", "{sql}");
        }
        let name = RelationName::new(None, "values_test".into());
        let omitted =
            prepare_insert(name.clone(), Some(vec!["id".into()]), vec![], &catalog, &[]).unwrap();
        assert_eq!(
            omitted
                .validate_copy_defaults(EvaluationContext::default())
                .unwrap_err()
                .code,
            "22001"
        );
        let supplied =
            prepare_insert(name, Some(vec!["label".into()]), vec![], &catalog, &[]).unwrap();
        supplied
            .validate_copy_defaults(EvaluationContext::default())
            .unwrap();
        run("CREATE EXTENSION vector", &mut catalog).unwrap();
        for (ty, first, second) in [
            ("jsonb", "'1.0'::jsonb", "'1'::jsonb"),
            ("float4", "'-0'::float4", "'0'::float4"),
            ("float8", "'-0'::float8", "'0'::float8"),
            ("halfvec", "'[0]'::halfvec", "'[-0]'::halfvec"),
        ] {
            run(
                &format!("CREATE TABLE identity_test (v {ty} DEFAULT {first})"),
                &mut catalog,
            )
            .unwrap();
            let plan = prepare_insert(
                RelationName::new(None, "identity_test".into()),
                None,
                vec![vec![]],
                &catalog,
                &[],
            )
            .unwrap();
            run("DROP TABLE identity_test", &mut catalog).unwrap();
            run(
                &format!("CREATE TABLE identity_test (v {ty} DEFAULT {second})"),
                &mut catalog,
            )
            .unwrap();
            assert_eq!(plan.validate_schema(&catalog).unwrap_err().code, "0A000");
            run("DROP TABLE identity_test", &mut catalog).unwrap();
        }
    }

    #[test]
    fn copy_planning_only_evaluates_immutable_default_prefixes() {
        for (ty, expression, startup, insertion) in [
            ("timestamp", "''::text::timestamp", None, "22007"),
            ("date", "''::text::date", None, "22007"),
            ("int[]", "'bad'::text::int[]", None, "22P02"),
            ("int", "'2026-12-07'::timestamp::text::int", None, "22P02"),
            (
                "timestamp",
                "40000::int2::text::timestamp",
                Some("22003"),
                "22003",
            ),
            ("varchar(2)[]", "'{long}'", Some("22001"), "22001"),
        ] {
            let mut catalog = Catalog::default();
            run(
                &format!("CREATE TABLE copy_values (id int, v {ty} DEFAULT {expression})"),
                &mut catalog,
            )
            .unwrap();
            let plan = prepare_insert(
                RelationName::new(None, "copy_values".into()),
                Some(vec!["id".into()]),
                vec![],
                &catalog,
                &[],
            )
            .unwrap();
            assert_eq!(
                plan.validate_copy_defaults(EvaluationContext::default())
                    .err()
                    .map(|e| e.code),
                startup,
                "{expression}"
            );
            assert_eq!(
                run("INSERT INTO copy_values (id) VALUES (1)", &mut catalog)
                    .err()
                    .unwrap()
                    .code,
                insertion,
                "{expression}"
            );
        }
    }
}
