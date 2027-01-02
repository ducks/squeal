use super::super::{functions::Function, parser::ExprKind, regclass::quote};
use super::*;

const MAX_STEPS: usize = 64;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredDefault {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) oid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) generation: Option<super::Generation>,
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
    Random,
    UuidV4,
    UuidV7,
    Now,
    NextvalNull,
}

impl<'de> serde::Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let source = String::deserialize(deserializer)?;
        match source.as_str() {
            "nextval" => Ok(Self::Nextval),
            "transaction_timestamp" => Ok(Self::TransactionTimestamp),
            "random" => Ok(Self::Random),
            "random_uuid" => Ok(Self::RandomUuid),
            "uuid_v7" => Ok(Self::UuidV7),
            "uuid_v4" => Ok(Self::UuidV4),
            "now" => Ok(Self::Now),
            "nextval_null" => Ok(Self::NextvalNull),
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
            oid: Option<u32>,
            generation: Option<super::Generation>,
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
            oid: stored.oid,
            generation: stored.generation,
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
        self.oid == other.oid
            && self.generation == other.generation
            && self.ty == other.ty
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
                | Type::Record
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
            Type::Date
                | Type::Timestamp(_)
                | Type::Timestamptz(_)
                | Type::Timetz(_)
                | Type::Regtype
                | Type::Regproc
                | Type::Array(_)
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
            if matches!(super::super::functions::named(name), Some(super::super::functions::Function::Random | super::super::functions::Function::Now | super::super::functions::Function::GenRandomUuid | super::super::functions::Function::UuidV4 | super::super::functions::Function::UuidV7)) =>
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

fn type_sql(ty: Type, catalog: &Catalog) -> Result<String> {
    Ok(match ty {
        Type::Array(element) => format!("{}[]", type_sql(element.ty(), catalog)?),
        Type::Domain(domain) => format!("information_schema.{}", domain.name()),
        Type::Composite(oid) => crate::sql::column_functions::format_type(
            oid,
            None,
            EvaluationContext {
                enums: Some(catalog.enum_types()),
                ..Default::default()
            },
        )?,
        Type::MultiRange(kind) if matches!(kind.range(), super::super::ranges::Kind::User(..)) => {
            let def = catalog
                .enum_types()
                .definitions
                .get(&(kind.range().oid() as u32))
                .ok_or_else(|| limit("missing default multirange type"))?;
            def.companion_sql()
        }
        Type::Enum(oid) | Type::Range(super::super::ranges::Kind::User(oid, _)) => quote(
            &catalog
                .enum_types()
                .definitions
                .get(&oid)
                .ok_or_else(|| limit("missing default enum type"))?
                .name,
        ),
        Type::Timestamp(Some(n)) => format!("timestamp({n}) without time zone"),
        Type::Timestamptz(Some(n)) => format!("timestamp({n}) with time zone"),
        Type::NumericModified { precision, scale } => format!("numeric({precision},{scale})"),
        Type::Timetz(Some(p)) => format!("time({p}) with time zone"),
        Type::IntervalModified(m) => crate::sql::column_functions::interval(m)?,
        Type::TimeModified(p) => format!("time({p}) without time zone"),
        Type::Character(n) => format!("character({n})"),
        Type::Varchar(Some(n)) => format!("character varying({n})"),
        Type::Bit(None) => "\"bit\"".into(),
        Type::Scalar(super::super::discovery::Kind::Bpchar) => "bpchar".into(),
        _ if ty.typmod() >= 0 => format!("{}({})", ty.display_name(), ty.typmod()),
        _ => ty.display_name().into(),
    })
}

fn quoted_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

// PostgreSQL ruleutils.c get_const_expr leaves only self-typing constants bare.
fn literal_sql(value: &Value, ty: Type, catalog: &Catalog, label: bool) -> Result<String> {
    let literal = match (ty, value) {
        (_, Value::Null) => "NULL".into(),
        (Type::Bool, Value::Bool(v)) => return Ok(v.to_string()),
        (Type::Int4, Value::Integer(n)) if *n >= 0 => return Ok(n.to_string()),
        (Type::Numeric, Value::Numeric(n)) => {
            let text = n.output();
            if !text.starts_with('-') && text.contains('.') {
                return Ok(text);
            }
            quoted_literal(&text)
        }
        _ => quoted_literal(
            &value
                .wire_with_context(EvaluationContext::default())
                .ok_or_else(|| limit("invalid stored default literal"))?,
        ),
    };
    if label {
        Ok(format!("{literal}::{}", type_sql(ty, catalog)?))
    } else {
        Ok(literal)
    }
}

fn generation_sql(
    expr: &Expr,
    catalog: &Catalog,
    pretty: bool,
    parent: u8,
    right: bool,
) -> Result<String> {
    let (sql, precedence) = match &expr.kind {
        ExprKind::Literal(v, ty) => return literal_sql(v, *ty, catalog, true),
        ExprKind::Column(None, name) => return Ok(quote(name)),
        ExprKind::UnaryPlus(child) | ExprKind::UnaryMinus(child) => {
            let sign = if matches!(expr.kind, ExprKind::UnaryPlus(_)) {
                "+"
            } else {
                "-"
            };
            (
                format!(
                    "{sign} {}",
                    generation_sql(child, catalog, pretty, 3, true)?
                ),
                3,
            )
        }
        ExprKind::Binary(op, a, b) => {
            let level = match op.as_str() {
                "+" | "-" => 1,
                "*" | "/" | "%" => 2,
                _ => return Err(limit("invalid generation operator")),
            };
            let a = generation_sql(a, catalog, pretty, level, false)?;
            let b = generation_sql(b, catalog, pretty, level, true)?;
            (format!("{a} {op} {b}"), level)
        }
        _ => return Err(limit("invalid generation expression")),
    };
    // Right children of the same precedence need parentheses to preserve grouping.
    if !pretty
        || precedence < parent
        || (precedence == parent && right)
        || (precedence == 3 && parent != 0)
    {
        Ok(format!("({sql})"))
    } else {
        Ok(sql)
    }
}

impl Catalog {
    // Defaults have their own identity space, independent of relation OIDs.
    pub(super) fn default_ids(&self) -> Result<impl Iterator<Item = u32> + use<>> {
        let mut seen = BTreeSet::new();
        for oid in self
            .tables
            .values()
            .flat_map(|t| t.defaults.values())
            .filter_map(|d| d.oid)
        {
            if oid < 16384 || !seen.insert(oid) {
                return Err(limit("invalid or duplicate column default OID"));
            }
        }
        Ok((16384..=u32::MAX).filter(move |id| !seen.contains(id)))
    }

    pub(in super::super) fn migrate_default_oids(&mut self) -> Result<bool> {
        let mut ids = self.default_ids()?;
        let mut changed = false;
        for table in self.tables.values_mut() {
            for default in table.defaults.values_mut() {
                if default.oid.is_none() && default.has_definition() {
                    default.oid = Some(
                        ids.next()
                            .ok_or_else(|| limit("default OID space exhausted"))?,
                    );
                    changed = true;
                }
            }
        }
        Ok(changed)
    }
}

impl StoredDefault {
    pub(super) fn has_definition(&self) -> bool {
        self.generation
            .as_ref()
            .map_or_else(|| !self.is_null_constant(), |mode| !mode.identity())
    }

    pub(super) fn is_null_constant(&self) -> bool {
        self.source.is_none() && self.value == Value::Null && self.steps.is_empty()
    }

    pub(super) fn node_tree(&self, catalog: &Catalog, target: Type) -> Result<Value> {
        if let Some(Generation::Stored(sql) | Generation::Virtual(sql)) = &self.generation {
            self.bound(target)?;
            let expr = super::super::parser::stored_expression(sql)?;
            return Ok(Value::GeneratedExpression(Box::new((
                generation_sql(&expr, catalog, false, 0, false)?,
                generation_sql(&expr, catalog, true, 0, false)?,
            ))));
        }
        self.expression(catalog, target).map(Value::Text)
    }

    fn expression(&self, catalog: &Catalog, target: Type) -> Result<String> {
        self.bound(target)?;
        let mut steps = self.steps.as_slice();
        let mut sql = match self.source {
            Some(Source::Nextval) => {
                let name = catalog
                    .sequence_ids
                    .iter()
                    .find_map(|(name, &id)| (Some(id) == self.sequence_id).then_some(name))
                    .ok_or_else(|| limit("missing default sequence"))?;
                let qualified = catalog.sequence_label(name)?;
                format!("nextval({}::regclass)", quoted_literal(&qualified))
            }
            Some(Source::NextvalNull) => "nextval(NULL::regclass)".into(),
            Some(Source::Random) => "random()".into(),
            Some(Source::RandomUuid) => "gen_random_uuid()".into(),
            Some(Source::UuidV7) => "uuidv7()".into(),
            Some(Source::UuidV4) => "uuidv4()".into(),
            Some(Source::Now) => "now()".into(),
            Some(Source::TransactionTimestamp) => match self.ty {
                Type::Timestamptz(Some(n)) => format!("CURRENT_TIMESTAMP({n})"),
                _ => "CURRENT_TIMESTAMP".into(),
            },
            None => {
                // The PostgreSQL grammar folds a leading minus into a decimal literal.
                let negative;
                let value =
                    if let (Value::Numeric(n), [Step::Minus, rest @ ..]) = (&self.value, steps) {
                        steps = rest;
                        negative = Value::Numeric(n.clone().negate());
                        &negative
                    } else {
                        &self.value
                    };
                // Format an explicit length coercion directly on the constant.
                match steps {
                    [
                        Step::Cast {
                            target,
                            explicit: true,
                        },
                        rest @ ..,
                    ] if target.base_type() == self.ty => {
                        steps = rest;
                        format!(
                            "{}::{}",
                            literal_sql(value, self.ty, catalog, false)?,
                            type_sql(*target, catalog)?
                        )
                    }
                    _ => literal_sql(value, self.ty, catalog, true)?,
                }
            }
        };
        for step in steps {
            sql = match step {
                Step::Cast {
                    explicit: false, ..
                } => continue,
                Step::Cast {
                    target,
                    explicit: true,
                } => format!("({sql})::{}", type_sql(*target, catalog)?),
                Step::Plus => format!("(+ {sql})"),
                Step::Minus => format!("(- {sql})"),
            };
        }
        Ok(sql)
    }

    pub(super) fn partition_default(&self) -> bool {
        self.generation.is_none()
            && (self.source.is_none()
                || self.source == Some(Source::Random) && self.steps.is_empty())
    }

    pub(super) fn validate_copy_planning(&self, context: EvaluationContext) -> Result<()> {
        if self.sequence_id.is_some() {
            return Err(SqlError::new(
                "0A000",
                "COPY omitting sequence-backed defaults is not supported",
            ));
        }
        if matches!(
            self.source,
            Some(
                Source::TransactionTimestamp
                    | Source::Now
                    | Source::Random
                    | Source::RandomUuid
                    | Source::UuidV4
                    | Source::UuidV7
            )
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
                    distinct_on: Default::default(),
                    distinct: false,
                    unions: Vec::new(),
                    exists_keys: None,
                    array_probe: false,
                    memberships: Vec::new(),
                    items: vec![Item::Expr(expr.clone(), None)],
                    sources: vec![],
                    filter: None,
                    group_by: vec![],
                    having: None,
                    order: vec![],
                    limit: None,
                    with_ties: false,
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
                let mut default = Self::from_bound(
                    Bound {
                        kind,
                        ty: Type::Int8,
                        label: "nextval".into(),
                    },
                    column,
                    expr.position,
                    context,
                )?;
                if call.null {
                    default.source = Some(Source::NextvalNull);
                }
                return Ok(default);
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
                        oid: None,
                        generation: None,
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
                        oid: None,
                        generation: None,
                        value: Value::Null,
                        ty: Type::Int8,
                        steps,
                        source: Some(Source::Nextval),
                        sequence_id: Some(id),
                    });
                }
                Kind::Random => {
                    steps.reverse();
                    return Ok(Self {
                        oid: None,
                        generation: None,
                        value: Value::Null,
                        ty: Type::Float8,
                        steps,
                        source: Some(Source::Random),
                        sequence_id: None,
                    });
                }
                Kind::RandomUuid(function) => {
                    steps.reverse();
                    return Ok(Self {
                        oid: None,
                        generation: None,
                        value: Value::Null,
                        ty: Type::Uuid,
                        steps,
                        source: Some(match function {
                            Function::UuidV4 => Source::UuidV4,
                            Function::UuidV7 => Source::UuidV7,
                            _ => Source::RandomUuid,
                        }),
                        sequence_id: None,
                    });
                }
                Kind::TransactionTimestamp(precision) => {
                    steps.reverse();
                    return Ok(Self {
                        oid: None,
                        generation: None,
                        value: Value::Null,
                        ty: Type::Timestamptz(precision),
                        steps,
                        source: Some(if bound.label == "now" {
                            Source::Now
                        } else {
                            Source::TransactionTimestamp
                        }),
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
            // validate_enums checks the row against its catalog descriptor.
            || (!matches!((&self.value,self.ty),(Value::Record(_), Type::Composite(_)))
                && !stored_value_valid(&self.value, self.ty))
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
            (Some(Source::NextvalNull), None)
                if self.ty == Type::Int8 && self.value == Value::Null =>
            {
                Kind::Literal(Value::Null)
            }
            (Some(Source::Now), None)
                if self.ty == Type::Timestamptz(None) && self.value == Value::Null =>
            {
                Kind::TransactionTimestamp(None)
            }
            (Some(Source::UuidV7), None) if self.ty == Type::Uuid && self.value == Value::Null => {
                Kind::RandomUuid(Function::UuidV7)
            }
            (Some(Source::UuidV4), None) if self.ty == Type::Uuid && self.value == Value::Null => {
                Kind::RandomUuid(Function::UuidV4)
            }
            (Some(Source::Random), None)
                if self.value == Value::Null && self.ty == Type::Float8 =>
            {
                Kind::Random
            }
            (Some(Source::RandomUuid), None)
                if self.value == Value::Null && self.ty == Type::Uuid =>
            {
                Kind::RandomUuid(Function::GenRandomUuid)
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

    pub(super) fn rename_enum_value(&mut self, oid: u32, old: &str, new: &str) {
        super::enum_catalog::rename_label(&mut self.value, oid, old, new);
    }

    pub(super) fn uses_row(&self, id: u32) -> bool {
        self.ty == Type::Composite(id)
            || self
                .steps
                .iter()
                .any(|step| matches!(step,Step::Cast{target,..} if *target==Type::Composite(id)))
    }

    pub(super) fn validate_enums(&self, registry: &super::super::enums::Registry) -> Result<()> {
        let valid_type = |ty| match ty {
            Type::Enum(oid) => registry.definition(oid).is_some(),
            Type::Composite(id) => registry.base.composites.contains_key(&id),
            Type::Range(kind) => kind.registered(registry),
            Type::MultiRange(kind) => kind.registered(registry),
            Type::Hstore(oid) => registry.hstore_oid() == Some(oid),
            Type::Halfvec(identity) => identity.registered(registry),
            Type::Vector(identity) => identity.registered(registry),
            _ => true,
        };
        if !valid_type(self.ty)
            || matches!((&self.value,self.ty), (Value::Record(r),Type::Composite(id)) if !r.matches_descriptor(&registry.base.composites[&id]))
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
            + match &self.generation {
                Some(Generation::Stored(sql) | Generation::Virtual(sql)) => sql.len(),
                _ => 0,
            }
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
    fn default_expressions_preserve_source_types_and_deferred_steps() {
        let mut catalog = Catalog::default();
        run(r#"CREATE SEQUENCE "Odd's Seq""#, &mut catalog).unwrap();
        let cases = [
            ("int DEFAULT 0", "0"),
            ("bigint DEFAULT '-31'::integer", "'-31'::integer"),
            ("smallint DEFAULT 1", "1"),
            ("bigint DEFAULT 0", "0"),
            ("double precision DEFAULT 0", "0"),
            ("varchar(50) DEFAULT 0", "0"),
            ("double precision DEFAULT 0.0", "0.0"),
            ("numeric(10,4) DEFAULT 1.0", "1.0"),
            ("numeric DEFAULT -1.00", "'-1.00'::numeric"),
            ("boolean DEFAULT false", "false"),
            ("boolean DEFAULT true", "true"),
            (
                "varchar(20) DEFAULT 'all'::varchar",
                "'all'::character varying",
            ),
            ("varchar DEFAULT ''::varchar", "''::character varying"),
            ("text DEFAULT 'it''s a test'", "'it''s a test'::text"),
            ("json DEFAULT '[]'::json", "'[]'::json"),
            ("jsonb DEFAULT '{}'::jsonb", "'{}'::jsonb"),
            ("int[] DEFAULT '{}'::integer[]", "'{}'::integer[]"),
            ("bigint[] DEFAULT '{}'::bigint[]", "'{}'::bigint[]"),
            (
                "varchar[] DEFAULT '{}'::varchar[]",
                "'{}'::character varying[]",
            ),
            ("text[] DEFAULT '{}'::text[]", "'{}'::text[]"),
            (
                "timestamp(6) DEFAULT CURRENT_TIMESTAMP",
                "CURRENT_TIMESTAMP",
            ),
            (
                "timestamp DEFAULT CURRENT_TIMESTAMP(3)",
                "CURRENT_TIMESTAMP(3)",
            ),
            ("timestamp DEFAULT now()", "now()"),
            ("uuid DEFAULT gen_random_uuid()", "gen_random_uuid()"),
            ("uuid DEFAULT uuidv7()", "uuidv7()"),
            ("uuid DEFAULT uuidv4()", "uuidv4()"),
            (
                r#"int DEFAULT nextval('public."Odd''s Seq"'::regclass)"#,
                r#"nextval('"Odd''s Seq"'::regclass)"#,
            ),
            ("bigint DEFAULT nextval(NULL)", "nextval(NULL::regclass)"),
            ("int DEFAULT 40000::int2", "(40000)::smallint"),
            (
                "varchar(3) DEFAULT 'long'::varchar(3)",
                "'long'::character varying(3)",
            ),
            ("int DEFAULT '2'::text::int", "('2'::text)::integer"),
            ("int DEFAULT +2", "(+ 2)"),
            ("int DEFAULT -1::smallint", "(- (1)::smallint)"),
            ("int DEFAULT NULL::smallint", "NULL::smallint"),
            ("int DEFAULT NULL", "NULL::integer"),
        ];
        let columns = cases
            .iter()
            .enumerate()
            .map(|(i, (definition, _))| format!("c{i} {definition}"))
            .collect::<Vec<_>>()
            .join(", ");
        run(&format!("CREATE TABLE probe ({columns})"), &mut catalog).unwrap();
        let saved = serde_json::to_vec(&catalog).unwrap();
        let restored: Catalog = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        for catalog in [&catalog, &restored] {
            let table = &catalog.tables["probe"];
            for (i, (definition, expected)) in cases.iter().enumerate() {
                let default = &table.defaults[&i];
                assert_eq!(
                    default.expression(catalog, table.columns[i].ty).unwrap(),
                    *expected,
                    "{definition}"
                );
                assert_eq!(
                    default.is_null_constant(),
                    *definition == "int DEFAULT NULL",
                    "{definition}"
                );
            }
            assert_eq!(serde_json::to_vec(catalog).unwrap(), saved);
        }
    }

    #[test]
    fn default_expressions_recover_legacy_sources_and_reject_missing_sequences() {
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        run("CREATE TABLE probe (id bigint DEFAULT nextval('ids'), t timestamp DEFAULT now(), u uuid DEFAULT uuidv4())", &mut catalog).unwrap();
        let mut saved = serde_json::to_value(&catalog).unwrap();
        let stored = &mut saved["tables"]["probe"]["defaults"];
        stored["1"]["source"] = "transaction_timestamp".into();
        stored["2"]["source"] = "random_uuid".into();
        let mut restored: Catalog = serde_json::from_value(saved).unwrap();
        restored.validate().unwrap();
        let defaults = &restored.tables["probe"].defaults;
        assert_eq!(
            defaults[&1]
                .expression(&restored, Type::Timestamp(None))
                .unwrap(),
            "CURRENT_TIMESTAMP"
        );
        assert_eq!(
            defaults[&2].expression(&restored, Type::Uuid).unwrap(),
            "gen_random_uuid()"
        );
        restored.sequence_ids.clear();
        assert!(defaults[&0].expression(&restored, Type::Int8).is_err());
    }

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
        let Statement::Create(_, definitions, ..) =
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
