pub(super) use super::parser::function::{DdlAction, DdlBlock};
mod describe;
mod outputs;
mod polymorphic;
pub(super) mod row_filter;
mod subscript_fold;
mod variadic;
use super::{
    bind::{self, Bound, Column, Kind},
    parser::{self, Item, Statement},
};
use polymorphic::polymorphic;

use super::types::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

pub(super) const MAX_ROUTINES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub schema: String,
    pub namespace: u32,
    pub name: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub event: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql: Option<Signature>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    #[serde(skip)]
    pub(super) temporary_operators: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) comparisons: BTreeMap<u32, Comparison>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) operators: BTreeMap<u32, super::operator::Operator>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) aggregates: BTreeMap<u32, super::aggregate_catalog::Definition>,
    version: u8,
    pub definitions: BTreeMap<u32, Definition>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) equalities: BTreeMap<u32, u32>,
    #[serde(skip)]
    programs: OnceLock<Arc<BTreeMap<u32, ScalarProgram>>>,
    #[serde(skip)]
    portals: OnceLock<Arc<BTreeMap<u32, parser::portal::Program>>>,
}

impl PartialEq for Registry {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
            && self.aggregates == other.aggregates
            && self.definitions == other.definitions
            && self.comparisons == other.comparisons
            && self.operators == other.operators
            && self.equalities == other.equalities
    }
}
impl Eq for Registry {}

impl Default for Registry {
    fn default() -> Self {
        Self {
            version: 1,
            temporary_operators: false,
            aggregates: Default::default(),
            definitions: BTreeMap::new(),
            comparisons: BTreeMap::new(),
            operators: BTreeMap::new(),
            equalities: BTreeMap::new(),
            programs: OnceLock::new(),
            portals: OnceLock::new(),
        }
    }
}

impl Registry {
    pub(super) fn named<'a>(
        &'a self,
        schema: &'a str,
        name: &'a str,
    ) -> impl Iterator<Item = (u32, &'a Definition)> {
        self.definitions
            .iter()
            .filter(move |(_, d)| d.schema == schema && d.name == name)
            .map(|(oid, d)| (*oid, d))
    }

    pub(super) fn resolve_signature(
        &self,
        schema: &str,
        name: &str,
        types: &[Type],
    ) -> Option<u32> {
        self.named(schema, name)
            .find_map(|(oid, d)| (d.types() == types).then_some(oid))
    }

    pub fn bytes(&self) -> usize {
        1024 + self
            .aggregates
            .values()
            .map(|a| {
                4096 + a.args.len() * 512
                    + a.comment.as_ref().map_or(0, |s| s.len() * 4)
                    + a.options.init.as_ref().map_or(0, |s| s.len() * 4)
            })
            .sum::<usize>()
            + (self.comparisons.len() + self.operators.len()) * 512
            + self
                .definitions
                .values()
                .map(|d| {
                    2048 + d
                        .sql
                        .as_ref()
                        .map_or(0, |s| (s.args.len() + s.outputs.len()) * 512)
                        + 4 * (d.schema.len() + d.name.len() + d.body.len())
                })
                .sum::<usize>()
    }

    pub(super) fn invalidate(&mut self) {
        self.programs.take();
        self.portals.take();
    }

    pub(super) fn constant_boolean(&self, oid: u32) -> Result<bool> {
        let unsupported =
            || SqlError::new("0A000", "index predicate requires a literal Boolean return");
        let sig = self
            .definitions
            .get(&oid)
            .and_then(|d| d.sql.as_ref())
            .ok_or_else(unsupported)?;
        if sig.volatility != b'i' {
            return Err(SqlError::new(
                "42P17",
                "functions in index predicate must be marked IMMUTABLE",
            ));
        }
        let program = self
            .programs
            .get()
            .and_then(|p| p.get(&oid))
            .ok_or_else(unsupported)?;
        if sig.result != Type::Bool
            || !sig.types().is_empty()
            || sig.setof
            || program.fold.is_some()
            || program.block.is_some()
            || program.notice.is_some()
            || program.execute_into
        {
            return Err(unsupported());
        }
        match &program.value.kind {
            Kind::Literal(Value::Bool(value)) => Ok(*value),
            _ => Err(unsupported()),
        }
    }

    /// SQL inlining can expose an immutable integer addition even when the
    /// function was declared with the default volatility. Never execute a
    /// volatile body during routing or recovery.
    pub(super) fn partition_offset(&self, oid: u32) -> Option<i32> {
        let def = self.definitions.get(&oid)?;
        let sig = def.sql.as_ref()?;
        if def.schema != "public"
            || sig.setof
            || sig.plpgsql
            || sig.procedure
            || sig.result != Type::Int4
            || sig.types() != [Type::Int4]
        {
            return None;
        }
        let program = self.programs.get()?.get(&oid)?;
        if program.discard.is_some()
            || program.block.is_some()
            || program.fold.is_some()
            || program.notice.is_some()
            || program.execute_into
        {
            return None;
        }
        let Kind::Binary(op, left, right) = &program.value.kind else {
            return None;
        };
        if op != "+" || !matches!(left.kind, Kind::Column(0) | Kind::Parameter(0)) {
            return None;
        }
        let Kind::Literal(Value::Integer(n)) = right.kind else {
            return None;
        };
        i32::try_from(n).ok()
    }

    // Partition validation runs during recovery without a session. Permit only
    // immutable scalar expressions that can be evaluated from the key and seed.
    pub(super) fn partition_hash_safe(&self, oid: u32) -> bool {
        fn safe(expr: &Bound) -> bool {
            if !matches!(
                expr.ty,
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Unknown
            ) {
                return false;
            }
            match &expr.kind {
                Kind::Column(_) | Kind::Parameter(_) | Kind::Literal(_) => true,
                Kind::Binary(_, a, b) => safe(a) && safe(b),
                Kind::Coalesce(args) => args.iter().all(safe),
                Kind::Cast(a, _)
                | Kind::CharLength(a, _)
                | Kind::Abs(a)
                | Kind::UnaryPlus(a)
                | Kind::UnaryMinus(a) => safe(a),
                _ => false,
            }
        }
        self.definitions
            .get(&oid)
            .and_then(|d| d.sql.as_ref())
            .is_some_and(|s| s.volatility == b'i' && !s.plpgsql)
            && self
                .programs
                .get()
                .and_then(|p| p.get(&oid))
                .is_some_and(|p| {
                    p.block.is_none()
                        && p.fold.is_none()
                        && p.notice.is_none()
                        && !p.execute_into
                        && safe(&p.value)
                })
    }

    pub(super) fn validate_uuid_check(&self, oid: u32) -> Result<()> {
        let Some(sig) = self.definitions.get(&oid).and_then(|d| d.sql.as_ref()) else {
            return Err(SqlError::new("2BP01", "missing domain check function"));
        };
        if sig.types() != [Type::Uuid] || sig.result != Type::Bool || sig.setof {
            return Err(SqlError::new(
                "42804",
                "domain check function must return boolean",
            ));
        }
        Ok(())
    }

    pub fn validate(&self, catalog: &super::engine::Catalog) -> Result<()> {
        let enums = catalog.enum_types();
        for oid in enums.definitions.values().filter_map(|d| d.uuid_check) {
            self.validate_uuid_check(oid)?;
        }
        let mut names = BTreeSet::new();
        let mut programs = BTreeMap::new();
        let mut portals = BTreeMap::new();
        if self.version != 1 || self.definitions.len() + self.aggregates.len() > MAX_ROUTINES {
            return Err(SqlError::new("54000", "invalid stored function registry"));
        }
        super::operator::validate(self)?;
        let mut operators = BTreeSet::new();
        if self.comparisons.len() > 128 {
            return Err(SqlError::new("54000", "too many comparison operators"));
        }
        for (&id, op) in &self.comparisons {
            if id < 16384
                || !operators.insert(&op.name)
                || op.name.is_empty()
                || op.name.len() > 63
                || !op.name.chars().all(|c| "<>=!|#@~%^&?".contains(c))
                || !matches!(
                    op.function.as_str(),
                    "int8eq" | "int8ne" | "int8lt" | "int8gt" | "int8le" | "int8ge"
                )
                || op.negator == id
                || (op.negator != 0
                    && self.comparisons.get(&op.negator).map(|peer| peer.negator) != Some(id))
                || (op.commutator != 0
                    && self
                        .comparisons
                        .get(&op.commutator)
                        .map(|peer| peer.commutator)
                        != Some(id))
            {
                return Err(SqlError::new("0A000", "invalid bigint comparison operator"));
            }
        }
        for (domain, oid) in &self.equalities {
            let valid=self.definitions.get(oid).and_then(|d|d.sql.as_ref()).is_some_and(|sig|{
                matches!(sig.types().as_slice(), [Type::Domain(a),Type::Domain(b)] if a==b && a.oid() as u32 == *domain) && sig.result==Type::Bool
            });
            if !valid {
                return Err(SqlError::new("2BP01", "missing domain equality function"));
            }
        }
        for (oid, definition) in &self.definitions {
            if *oid < 16384
                || definition.namespace == 0
                || [&definition.schema, &definition.name]
                    .iter()
                    .any(|s| s.is_empty() || s.len() > 63 || s.contains('\0'))
                || definition.body.len() > super::plpgsql::MAX_BODY_BYTES
                || definition.body.contains('\0')
                || !names.insert((
                    &definition.schema,
                    &definition.name,
                    definition
                        .types()
                        .iter()
                        .map(|ty| ty.oid())
                        .collect::<Vec<_>>(),
                ))
            {
                return Err(SqlError::new("54000", "invalid stored function definition"));
            }
            if definition.event && definition.sql.is_some() {
                return Err(SqlError::new("54000", "invalid event trigger definition"));
            }
            if let Some(sql) = &definition.sql {
                sql.validate_variadic()?;
                if !sql.literals.is_empty() {
                    if sql.procedure
                        || sql.variadic
                        || sql.setof
                        || sql.internal
                        || sql.module.is_some()
                        || sql.plpgsql
                        || sql.polymorphic()
                        || !sql.outputs.is_empty()
                        || sql.literals.len() > sql.args.len()
                    {
                        return Err(SqlError::new("0A000", "unsupported function defaults"));
                    }
                    for ((_, ty), literal) in sql.args.iter().rev().zip(sql.literals.iter().rev()) {
                        if *ty != Type::Text
                            && !matches!(ty, Type::Composite(id) if enums.base.row_types.values().any(|(_,oid)| oid==id))
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported function argument default type",
                            ));
                        }
                        cast_context(
                            Value::Text(literal.clone()),
                            Type::Unknown,
                            *ty,
                            false,
                            EvaluationContext {
                                enums: Some(enums),
                                ..Default::default()
                            },
                        )?;
                    }
                }
                if sql.atomic_targets.is_some()
                    && (!sql.procedure
                        || sql.plpgsql
                        || !sql.outputs.is_empty()
                        || sql.variadic
                        || sql.polymorphic())
                {
                    return Err(SqlError::new(
                        "0A000",
                        "invalid SQL-standard procedure signature",
                    ));
                }
                if !sql.defaults.is_empty()
                    && (!sql.procedure
                        || sql.variadic
                        || sql.defaults.len() > sql.args.len()
                        || sql
                            .args
                            .iter()
                            .rev()
                            .take(sql.defaults.len())
                            .any(|a| a.1 != Type::Int4))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "invalid procedure argument defaults",
                    ));
                }
                if !enums.valid_domain(sql.result)
                    || sql.args.iter().any(|(_, ty)| !enums.valid_domain(*ty))
                {
                    return Err(SqlError::new(
                        "42704",
                        "function domain type no longer exists",
                    ));
                }
                if sql
                    .args
                    .iter()
                    .map(|(_, ty)| *ty)
                    .chain([sql.result])
                    .any(|ty| matches!(ty,Type::Enum(oid) if enums.definition(oid).is_none()))
                {
                    return Err(SqlError::new(
                        "42704",
                        "function enum type no longer exists",
                    ));
                }
                for ty in sql
                    .args
                    .iter()
                    .map(|arg| arg.1)
                    .chain([sql.result])
                    .chain(sql.outputs.iter().map(|o| o.ty))
                {
                    use super::array::Element;
                    match ty {
                        Type::Range(kind) | Type::Array(Element::Range(kind))
                            if !kind.registered(enums) =>
                        {
                            return Err(SqlError::new(
                                "42704",
                                "function range type no longer exists",
                            ));
                        }
                        Type::Array(e @ Element::Enum(oid, _))
                            if enums.array_element(oid) != Some(e) =>
                        {
                            return Err(SqlError::new(
                                "42704",
                                "function enum array type no longer exists",
                            ));
                        }
                        _ => {}
                    }
                }
                sql.validate_result(sql.result)?;
                sql.validate_outputs(enums)?;
                if let Some(name) = &sql.output_name {
                    if name.is_empty()
                        || name.len() > 63
                        || name.contains('\0')
                        || sql.plpgsql
                        || sql.internal
                        || sql.module.is_some()
                        || sql.setof
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported function output parameter",
                        ));
                    }
                    if sql.args.iter().any(|(n, _)| n.as_ref() == Some(name)) {
                        return Err(SqlError::new(
                            "42P13",
                            format!("parameter name \"{name}\" used more than once"),
                        ));
                    }
                }
                sql.constant_row(&definition.body, enums)?;
                if sql.plpgsql
                    && (sql.module.is_some()
                        || sql.return_body
                        || sql.args.iter().any(|(_, ty)| {
                            !matches!(ty, Type::AnyEnum | Type::AnyRange | Type::AnyMultiRange)
                                && polymorphic(*ty)
                        }))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported scalar PL/pgSQL signature",
                    ));
                }
                if sql.args.iter().any(|a| a.1 == Type::Internal)
                    && !super::operator::support(definition)
                    && !(sql.internal && definition.body == "varcharrecv")
                {
                    return Err(SqlError::new("0A000", "unsupported internal argument"));
                }
                if sql.procedure {
                    if sql.module.is_some()
                        || sql.return_body
                        || sql.result
                            != if sql.outputs.is_empty() {
                                Type::Void
                            } else {
                                Type::Record
                            }
                        || sql.setof
                        || sql.internal
                        || sql.strict
                        || sql.leakproof
                        || sql.volatility != b'v'
                        || sql.parallel != b'u'
                        || sql.plpgsql && (!sql.outputs.is_empty() || sql.polymorphic())
                    {
                        return Err(SqlError::new("0A000", "invalid procedure signature"));
                    }
                    sql.input_columns()?;
                    if sql.plpgsql {
                        parser::function::empty_procedure(&definition.body)?;
                    } else {
                        let body = parser::function::sql_procedure(
                            &definition.body,
                            enums,
                            sql.args.len(),
                        )?;
                        if !sql.outputs.is_empty() {
                            match body.last() {
                                Some(Statement::Select(q))
                                    if q.items.len() == sql.outputs.len() => {}
                                Some(Statement::Call(..)) => {
                                    let mut err = SqlError::new(
                                        "0A000",
                                        "calling procedures with output arguments is not supported in SQL functions",
                                    );
                                    err.context = Some(
                                        format!("SQL function \"{}\"", definition.name).into(),
                                    );
                                    return Err(err);
                                }
                                _ => {
                                    return Err(SqlError::new(
                                        "42P13",
                                        "return type mismatch in SQL function",
                                    ));
                                }
                            }
                        }
                    }
                    continue;
                }
                if sql.plpgsql && sql.setof && !sql.args.is_empty() {
                    if parser::local_sql::Formatted::parse(definition)?.is_some() {
                        continue;
                    }
                    parser::function::dynamic(&definition.body, sql)?;
                    continue;
                }
                if sql.plpgsql && sql.setof && !sql.outputs.is_empty() {
                    parser::function::return_query(&definition.body, enums)?;
                    continue;
                }
                if sql.integer_values() {
                    parser::function::integer_values(&definition.body)?;
                } else if definition.scalar_lookup()?.is_some() {
                    continue;
                } else if row_filter::eligible(sql) {
                    row_filter::compile(definition, sql, enums)?;
                } else if sql.setof && sql.outputs.is_empty() {
                    sql.set_source(&definition.body, catalog)?;
                } else if sql.internal {
                    if !super::operator::support(definition) {
                        let (id, layout, operation) = super::base::internal(&definition.body, sql)?;
                        if operation == super::base::Internal::Lower
                            && enums.base.layout(Type::Base(id))? != layout
                        {
                            return Err(SqlError::new(
                                "42804",
                                "lower requires a varchar-compatible type",
                            ));
                        }
                        if operation == super::base::Internal::HashInt4
                            && !matches!(enums.base.types.get(&id), Some(None))
                            && enums.base.layout(Type::Base(id))? != layout
                        {
                            return Err(SqlError::new(
                                "42804",
                                "hashint4 requires a four-byte integer layout",
                            ));
                        }
                    }
                } else if let Some(path) = &sql.module {
                    super::regress_module::validate(path, &definition.body, sql)?;
                    if definition.body == "pt_in_widget"
                        && enums.base.layout(sql.args[1].1)? != super::base::Layout::Widget
                    {
                        return Err(SqlError::new(
                            "42804",
                            "point containment requires a widget layout",
                        ));
                    }
                } else if sql.polymorphic() {
                    sql.shape(&definition.body, Some(enums))?;
                } else {
                    if definition
                        .table_commands(Some(enums), super::SearchPath::Public)?
                        .is_some()
                    {
                        continue;
                    }
                    if parser::local_sql::compile(definition)?.is_some()
                        || parser::local_sql::notice_loop(definition)?.is_some()
                        || parser::local_sql::Formatted::parse(definition)?.is_some()
                        || definition.return_from()?.is_some()
                        || definition.ddl_block()?.is_some()
                        || parser::function::index_ddl(definition)?.is_some()
                    {
                        continue;
                    }
                    if let Some(program) = parser::portal::compile(&definition.body, sql)? {
                        portals.insert(*oid, program);
                    } else {
                        programs.insert(*oid, sql.compile(&definition.body, self, Some(enums))?);
                    }
                }
            }
        }
        self.portals.get_or_init(|| Arc::new(portals));
        self.programs.get_or_init(|| Arc::new(programs));
        Ok(())
    }

    pub(super) fn invoke(
        &self,
        oid: u32,
        columns: &[super::Column],
        row: &mut [Value],
        context: EvaluationContext<'_>,
        operation: &str,
        after: bool,
    ) -> Result<super::plpgsql::Action> {
        let definition = self
            .definitions
            .get(&oid)
            .filter(|d| d.sql.is_none() && !d.event)
            .ok_or_else(|| SqlError::new("42704", "trigger function identity no longer exists"))?;
        super::plpgsql::Program::compile(&definition.body)?.invoke_event(
            columns,
            row,
            EvaluationContext {
                routines: Some(self),
                ..context
            },
            operation,
            after,
        )
    }
}

pub(super) fn conflicts_with_public_function(name: &str) -> bool {
    super::functions::named(name).is_some()
        || super::extensions::HSTORE_FUNCTIONS.contains(&name)
        || super::extensions::TRIGRAM_FUNCTIONS.contains(&name)
        || super::keywords::QUOTED.contains(&name)
        || matches!(
            name,
            "float8"
                | "factorial"
                | "justify_days"
                | "justify_hours"
                | "justify_interval"
                | "isfinite"
                | "pg_lsn"
                | "array_eq"
                | "count"
                | "sum"
                | "min"
                | "max"
                | "bool_or"
                | "bool_and"
                | "every"
                | "json_agg"
                | "lag"
                | "row_number"
                | "get_bit"
                | "set_bit"
                | "bit_count"
                | "substring"
                | "overlay"
                | "json_build_object"
                | "unaccent"
                | "nextval"
                | "currval"
                | "lastval"
                | "setval"
                | "pg_restore_relation_stats"
                | "pg_clear_relation_stats"
                | "pg_clear_attribute_stats"
                | "pg_restore_attribute_stats"
                | "set_config"
        )
        || super::vector_functions::named(name).is_some()
}

pub(super) const MAX_ARGS: usize = 16;

#[derive(Clone, Debug)]
pub struct Body {
    pub event: bool,
    pub source: String,
    pub sql: Option<Signature>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub name: String,
    pub ty: Type,
    pub input: Option<usize>,
    // Number of input arguments preceding a pure OUT in declaration order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_input: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signature {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atomic_targets: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defaults: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literals: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub procedure: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub variadic: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<Output>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setof: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
    #[serde(default)]
    pub plpgsql: bool,
    pub args: Vec<(Option<String>, Type)>,
    pub result: Type,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub strict: bool,
    #[serde(default)]
    pub leakproof: bool,
    #[serde(default)]
    pub return_body: bool,
    pub volatility: u8,
    pub parallel: u8,
}

impl Body {
    pub(super) fn types(&self) -> Vec<Type> {
        self.sql.as_ref().map_or_else(Vec::new, Signature::types)
    }
}

impl Definition {
    pub(super) fn types(&self) -> Vec<Type> {
        self.sql.as_ref().map_or_else(Vec::new, Signature::types)
    }
}

fn supported(ty: Type) -> bool {
    matches!(
        ty.domain_base(),
        Type::Uuid
            | Type::Base(_)
            | Type::Composite(_)
            | super::txid::XID
            | super::txid::XID8
            | super::txid::PG_SNAPSHOT
            | Type::Array(_)
            | Type::Numeric
            | Type::Int4Range
            | Type::Int4MultiRange
            | Type::MultiRange(_)
            | Type::Range(_)
            | Type::Date
            | Type::Timestamp(_)
            | Type::Timestamptz(_)
            | Type::Bool
            | Type::Float4
            | Type::Float8
            | Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Text
            | Type::Bytea
            | Type::Regclass
            | Type::Record
            | Type::Enum(_)
    )
}

pub(super) fn scalar(expr: &Bound) -> bool {
    (supported(expr.ty) || expr.ty == Type::Unknown)
        && match &expr.kind {
            Kind::Column(_) | Kind::Parameter(_) | Kind::Literal(_) | Kind::Random => true,
            Kind::Row(args) if matches!(expr.ty, Type::Composite(_)) => args.iter().all(scalar),
            Kind::Size(_, args) | Kind::Txid(_, args) => args.iter().all(scalar),
            Kind::Field(a, _)
            | Kind::Cast(a, _)
            | Kind::Justify(_, a)
            | Kind::IsFinite(a)
            | Kind::Floor(a)
            | Kind::Abs(a)
            | Kind::UnaryPlus(a)
            | Kind::UnaryMinus(a)
            | Kind::Not(a)
            | Kind::Is(a, ..)
            | Kind::CharLength(a, _)
            | Kind::CaseMap(_, a) => scalar(a),
            Kind::Binary(_, a, b) | Kind::NullIf(a, b) => scalar(a) && scalar(b),
            Kind::Case(branches, fallback, test) => {
                test.as_deref().is_none_or(scalar)
                    && scalar(fallback)
                    && branches.iter().all(|(a, b)| scalar(a) && scalar(b))
            }
            Kind::RangeCall(_, args)
            | Kind::MultiRange(_, args)
            | Kind::ArrayRows(_, args)
            | Kind::ArrayConstructor(_, args, _)
            | Kind::SqlCall(_, args)
            | Kind::BitString(_, args)
            | Kind::BinaryString(_, args)
            | Kind::Coalesce(args)
            | Kind::MinMax(_, args) => args.iter().all(scalar),
            _ => false,
        }
}

pub(super) fn implicit(from: Type, to: Type) -> bool {
    from.domain_base() == to.domain_base()
        || from == Type::Unknown
        || matches!(
            (from, to),
            (Type::Int2, Type::Int4 | Type::Int8)
                | (Type::Int4, Type::Int8 | Type::Oid)
                | (Type::Varchar(_) | Type::Name, Type::Text)
        )
}

impl Signature {
    fn call_signature(&self) -> Self {
        let mut full = self.clone();
        full.args = self
            .declared_args()
            .into_iter()
            .map(|(n, t, _)| (Some(n.to_owned()), t))
            .collect();
        full
    }

    pub(in crate::sql) fn declared_args(&self) -> Vec<(&str, Type, u8)> {
        let mut args: Vec<_> = self
            .args
            .iter()
            .map(|(name, ty)| (name.as_deref().unwrap_or_default(), *ty, b'i'))
            .collect();
        if self.variadic {
            if let Some(last) = args.last_mut() {
                last.2 = b'v';
            }
        }
        for output in &self.outputs {
            if let Some(i) = output.input {
                args[i].2 = b'b';
            }
        }

        for (added, output) in self
            .outputs
            .iter()
            .filter(|o| o.input.is_none())
            .enumerate()
        {
            let i = output.before_input.unwrap_or(self.args.len()) + added;
            args.insert(
                i,
                (
                    output.name.as_str(),
                    output.ty,
                    if self.setof { b't' } else { b'o' },
                ),
            );
        }
        args
    }

    pub(super) fn integer_values(&self) -> bool {
        self.setof
            && self.result == Type::Int4
            && self.types() == [Type::Int4]
            && self.outputs.is_empty()
            && !self.internal
            && !self.plpgsql
            && self.module.is_none()
            && !self.procedure
            && !self.variadic
            && self.defaults.is_empty()
            && self.literals.is_empty()
    }

    pub(super) fn set_source(
        &self,
        body: &str,
        catalog: &super::engine::Catalog,
    ) -> Result<super::relation::RelationName> {
        let registry = catalog.enum_types();
        use parser::Source;
        let unsupported = || {
            SqlError::new(
                "0A000",
                "set-returning SQL function requires a direct typed table scan",
            )
        };
        let Type::Composite(id) = self.result else {
            return Err(unsupported());
        };
        if !self.args.is_empty() || self.internal || self.plpgsql || self.module.is_some() {
            return Err(unsupported());
        }
        let Statement::Select(query) =
            parser::parse_with_path(body, Some(registry), super::SearchPath::Public)?
        else {
            return Err(unsupported());
        };
        let [Source::Table(table, _)] = query.sources.as_slice() else {
            return Err(unsupported());
        };
        if !matches!(query.items.as_slice(), [Item::Star(None)])
            || query.distinct
            || !query.unions.is_empty()
            || query.filter.is_some()
            || query.having.is_some()
            || !query.group_by.is_empty()
            || !query.order.is_empty()
            || query.limit.is_some()
            || query.offset.is_some()
        {
            return Err(unsupported());
        }
        table.require_public_write()?;
        if registry.base.tables.get(&table.name) != Some(&id)
            && !catalog.matches_composite(&table.name, id)
        {
            return Err(SqlError::new(
                "42P13",
                "return type mismatch in SQL function",
            ));
        }
        Ok(table.clone())
    }

    pub(super) fn types(&self) -> Vec<Type> {
        self.args.iter().map(|(_, ty)| *ty).collect()
    }

    fn input_columns(&self) -> Result<Vec<Column>> {
        let unsupported =
            || SqlError::new("0A000", "SQL functions require one supported scalar SELECT");
        if self.args.len() > MAX_ARGS
            || (!self.procedure
                && self.result != Type::Void
                && !supported(self.result)
                && !polymorphic(self.result))
            || !matches!(self.volatility, b'i' | b's' | b'v')
            || !matches!(self.parallel, b's' | b'r' | b'u')
        {
            return Err(unsupported());
        }
        let mut names = BTreeSet::new();
        let mut columns = Vec::new();
        for (name, ty) in &self.args {
            if !supported(*ty) && !polymorphic(*ty)
                || name
                    .as_ref()
                    .is_some_and(|n| n.is_empty() || n.len() > 63 || n.contains('\0'))
            {
                return Err(unsupported());
            }
            if name.as_ref().is_some_and(|n| !names.insert(n)) {
                return Err(SqlError::new("42P13", "parameter name used more than once"));
            }
            columns.push(Column {
                qualifier: None,
                name: name.clone().unwrap_or_default(),
                ty: *ty,
            });
        }
        Ok(columns)
    }

    pub(super) fn constant_row(
        &self,
        source: &str,
        enums: &super::enums::Registry,
    ) -> Result<Option<u32>> {
        if self.return_body
            && let Type::Composite(id) = self.result
        {
            let (_, body, _) = self.shape(source, Some(enums))?;
            if let parser::ExprKind::Cast(input, ty, ..) = &body.value.kind
                && *ty == self.result
                && let parser::ExprKind::Literal(Value::Text(text), Type::Unknown) = &input.kind
            {
                cast_context(
                    Value::Text(text.clone()),
                    Type::Unknown,
                    *ty,
                    false,
                    EvaluationContext {
                        enums: Some(enums),
                        ..Default::default()
                    },
                )?;
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
    fn shape(
        &self,
        body: &str,
        enums: Option<&super::enums::Registry>,
    ) -> Result<(
        Vec<Column>,
        parser::function::ScalarBody,
        Option<subscript_fold::Fold>,
    )> {
        let unsupported =
            || SqlError::new("0A000", "SQL functions require one supported scalar SELECT");
        let columns = self.input_columns()?;
        if self.plpgsql {
            return Ok((
                columns,
                parser::function::scalar_body(body, enums, &self.args)?,
                None,
            ));
        }
        let Statement::Select(mut select) =
            parser::parse_with_path(body, enums, super::SearchPath::Public)?
        else {
            return Err(unsupported());
        };
        let row_result = if let Type::Composite(id) = self.result
            && self.outputs.is_empty()
            && !self.setof
        {
            enums.and_then(|e| e.base.composites.get(&id))
        } else {
            None
        };
        if let Some(fields) = row_result
            && select.items.len() != 1
            && fields.len() != select.items.len()
        {
            return Err(SqlError::new(
                "42P13",
                "return type mismatch in SQL function",
            ));
        }
        if row_result.is_none() && select.items.len() != self.outputs.len().max(1)
            || !select
                .items
                .iter()
                .all(|item| matches!(item, Item::Expr(_, _)))
            || select.distinct
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || select.filter.is_some()
            || select.having.is_some()
            || !select.group_by.is_empty()
            || !select.order.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
        {
            return Err(unsupported());
        }
        if !select.sources.is_empty() {
            if !self.outputs.is_empty() || self.setof {
                return Err(unsupported());
            }
            let (expr, fold) = subscript_fold::Fold::parse(select)?;
            return Ok((
                columns,
                parser::function::ScalarBody {
                    value: expr,
                    execute_into: false,
                    discard: None,
                    notice: None,
                },
                Some(fold),
            ));
        }
        if self.outputs.len() > 1 || self.setof || row_result.is_some() && select.items.len() > 1 {
            let fields = select
                .items
                .into_iter()
                .map(|item| {
                    let Item::Expr(expr, _) = item else {
                        return Err(unsupported());
                    };
                    Ok(expr)
                })
                .collect::<Result<_>>()?;
            return Ok((
                columns,
                parser::function::ScalarBody {
                    execute_into: false,
                    discard: None,
                    value: parser::Expr {
                        position: 1,
                        kind: parser::ExprKind::Row(fields),
                    },
                    notice: None,
                },
                None,
            ));
        }
        let Some(Item::Expr(expr, _)) = select.items.pop() else {
            return Err(unsupported());
        };
        Ok((
            columns,
            parser::function::ScalarBody {
                execute_into: false,
                discard: None,
                value: expr,
                notice: None,
            },
            None,
        ))
    }

    fn compile(
        &self,
        body: &str,
        registry: &Registry,
        enums: Option<&super::enums::Registry>,
    ) -> Result<ScalarProgram> {
        let unsupported =
            || SqlError::new("0A000", "SQL functions require one supported scalar SELECT");
        if self.plpgsql && self.outputs.is_empty() && !self.setof {
            if let Some((block, value)) =
                parser::scalar_block::compile(body, self, registry, enums)?
            {
                if self.result != Type::Void {
                    self.input_columns()?;
                }
                return Ok(ScalarProgram {
                    fold: None,
                    block: Some(block),
                    value,
                    execute_into: false,
                    discard: None,
                    notice: None,
                });
            }
        }
        if self.result == Type::Void && self.plpgsql {
            if parser::function::empty_block(body)? {
                return Ok(ScalarProgram {
                    fold: None,
                    block: None,
                    execute_into: false,
                    discard: None,
                    notice: None,
                    value: Bound {
                        ty: Type::Void,
                        kind: Kind::Literal(Value::Text(String::new())),
                        label: String::new(),
                    },
                });
            }
            let (expr, message, code, notice) = parser::function::perform_handler(body, enums)?;
            let mut row = vec![expr];
            super::parameters::resolve_rows(std::slice::from_mut(&mut row), &self.types())?;
            let columns = self
                .args
                .iter()
                .map(|(name, ty)| Column {
                    qualifier: None,
                    name: name.clone().unwrap_or_default(),
                    ty: *ty,
                })
                .collect::<Vec<_>>();
            let bound = bind::bind_with_context(
                &row[0],
                &columns,
                BindingContext {
                    routines: Some(registry),
                    enums,
                    ..Default::default()
                },
            )?;
            if !scalar(&bound) || self.args.iter().any(|(_, ty)| !supported(*ty)) {
                return Err(unsupported());
            }
            return Ok(ScalarProgram {
                fold: None,
                block: None,
                execute_into: false,
                discard: None,
                notice: None,
                value: Bound {
                    ty: Type::Void,
                    kind: Kind::Perform(Box::new(bound), Box::new((message, code, notice))),
                    label: String::new(),
                },
            });
        }
        let (mut columns, body, fold) = self.shape(body, enums)?;
        let fold = fold
            .map(|f| {
                f.bind(
                    self,
                    &mut columns,
                    BindingContext {
                        routines: Some(registry),
                        enums,
                        ..Default::default()
                    },
                )
            })
            .transpose()?;
        if body.execute_into
            && (self.result != Type::Text || !self.outputs.is_empty() || self.setof)
        {
            return Err(unsupported());
        }
        let notice = body
            .notice
            .map(|(message, arg)| {
                let bound = bind::bind_with_context(
                    &arg,
                    &columns,
                    BindingContext {
                        enums,
                        ..Default::default()
                    },
                )?;
                if !matches!(
                    bound.kind,
                    Kind::Zone(super::zone_call::Operation::Setting, _)
                        | Kind::Column(_)
                        | Kind::Literal(_)
                ) || bound.ty != Type::Text
                {
                    return Err(unsupported());
                }
                Ok((message, bound))
            })
            .transpose()?;
        let mut row = vec![body.value];
        super::parameters::resolve_rows(std::slice::from_mut(&mut row), &self.types())?;
        let expr = &row[0];
        // Bind against signatures only. Expanding callees here would recurse during CREATE.
        let bound = bind::bind_with_context(
            expr,
            &columns,
            BindingContext {
                routines: Some(registry),
                enums,
                ..Default::default()
            },
        )?;
        if self.outputs.len() > 1 || self.setof {
            return self.compile_outputs(bound);
        }
        let bound = if let Type::Composite(id) = self.result
            && bound.ty != self.result
        {
            let fields = enums
                .and_then(|e| e.base.composites.get(&id))
                .ok_or_else(unsupported)?;
            let mismatch = || SqlError::new("42P13", "return type mismatch in SQL function");
            let Kind::Row(items) = &bound.kind else {
                return Err(mismatch());
            };
            if items.len() != fields.len()
                || !items
                    .iter()
                    .zip(fields)
                    .all(|(v, (_, ty))| v.ty == Type::Unknown || implicit(v.ty, *ty))
            {
                return Err(mismatch());
            }
            bind::coerce_with_context(
                bound,
                self.result,
                BindingContext {
                    enums,
                    ..Default::default()
                },
            )?
        } else {
            bound
        };
        if !scalar(&bound) {
            return Err(unsupported());
        }
        // An unresolved SELECT target becomes text before the return type check.
        let bound = if bound.ty == Type::Unknown {
            bind::coerce(bound, Type::Text)?
        } else {
            bound
        };
        if self.result == Type::Void && !self.plpgsql && self.outputs.is_empty() {
            return Ok(ScalarProgram {
                fold,
                block: None,
                execute_into: false,
                discard: Some(Box::new(bound)),
                notice: None,
                value: Bound {
                    ty: Type::Void,
                    kind: Kind::Literal(Value::Null),
                    label: String::new(),
                },
            });
        }
        if !implicit(bound.ty, self.result) {
            return Err(SqlError::new(
                "42P13",
                "return type mismatch in SQL function",
            ));
        }
        Ok(ScalarProgram {
            fold,
            block: None,
            execute_into: body.execute_into,
            discard: body
                .discard
                .map(|expr| bind::bind(&expr, &[]).map(Box::new))
                .transpose()?,
            value: bind::coerce_with_context(
                bound,
                self.result,
                BindingContext {
                    enums,
                    ..Default::default()
                },
            )?,
            notice,
        })
    }
}

#[derive(Debug, Clone)]
struct ScalarProgram {
    fold: Option<Box<subscript_fold::Plan>>,
    block: Option<parser::scalar_block::Block>,
    execute_into: bool,
    discard: Option<Box<Bound>>,
    notice: Option<(String, Bound)>,
    value: Bound,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub(super) oid: u32,
    arg_types: Vec<Type>,
    pub volatile: bool,
}

pub(super) fn bind_call<'a>(
    name: &str,
    candidates: impl Iterator<Item = (u32, &'a Definition)>,
    args: Vec<Bound>,
    context: BindingContext,
) -> Result<Bound> {
    bind_resolved(name, candidates, args, context, CallSite::Scalar).map(|(call, _, _)| call)
}

pub(super) fn bind_from(
    name: &str,
    args: Vec<Bound>,
    context: BindingContext,
) -> Result<(Bound, Vec<Column>, bool)> {
    let unsupported = || SqlError::new("42883", format!("unsupported table function: {name}"));
    let registry = context
        .routines
        .filter(|_| context.search_path.public_visible(None))
        .ok_or_else(unsupported)?;
    bind_resolved(
        name,
        registry.named("public", name),
        args,
        context,
        CallSite::From,
    )
}

enum CallSite {
    Scalar,
    From,
    Procedure,
}

pub(super) fn bind_procedure<'a>(
    name: &str,
    candidates: impl Iterator<Item = (u32, &'a Definition)>,
    args: Vec<Bound>,
    labels: &[Option<String>],
    context: BindingContext,
) -> Result<(u32, Vec<Bound>, Vec<Column>)> {
    let candidates = candidates.collect::<Vec<_>>();
    if labels.iter().all(Option::is_none)
        && !candidates
            .iter()
            .any(|(_, d)| d.sql.as_ref().is_some_and(|sig| !sig.defaults.is_empty()))
    {
        return resolve_procedure(name, candidates.into_iter(), args, context);
    }
    let mut best = None;
    let mut ambiguous = false;
    for &(oid, d) in &candidates {
        let Some(sig) = d.sql.as_ref().filter(|s| s.procedure) else {
            continue;
        };
        let mut slots = vec![None; sig.declared_args().len()];
        let declared = sig.declared_args();
        if sig.variadic && labels.iter().all(Option::is_none) {
            slots.resize(args.len(), None);
        }
        let mut exact = 0usize;
        let mut viable = true;
        for (i, (label, arg)) in labels.iter().zip(&args).enumerate() {
            let index = match label {
                Some(label) => declared.iter().position(|(n, _, _)| n == label),
                None => Some(i),
            };
            let Some((index, slot)) = index.and_then(|i| slots.get_mut(i).map(|s| (i, s))) else {
                viable = false;
                break;
            };
            if slot.replace(arg.clone()).is_some() {
                viable = false;
                break;
            }
            exact += usize::from(declared.get(index).is_some_and(|(_, ty, _)| *ty == arg.ty));
        }
        if !viable {
            continue;
        }
        let start = declared.len().saturating_sub(sig.defaults.len());
        for (slot, default) in slots.iter_mut().skip(start).zip(&sig.defaults) {
            slot.get_or_insert_with(|| Bound {
                kind: Kind::Literal(Value::Integer(i64::from(*default))),
                ty: Type::Int4,
                label: String::new(),
            });
        }
        let Some(ordered) = slots.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        let bound = match resolve_procedure(name, std::iter::once((oid, d)), ordered, context) {
            Ok(b) => b,
            Err(e) if e.code == "42883" => continue,
            Err(e) => return Err(e),
        };
        match &best {
            Some((score, _)) if *score > exact => {}
            Some((score, _)) if *score == exact => ambiguous = true,
            _ => {
                best = Some((exact, bound));
                ambiguous = false;
            }
        }
    }
    if ambiguous {
        return Err(SqlError::new(
            "42725",
            format!("procedure {name} is not unique"),
        ));
    }
    if let Some((_, bound)) = best {
        return Ok(bound);
    }
    resolve_procedure(name, std::iter::empty(), args, context)
}

fn resolve_procedure<'a>(
    name: &str,
    candidates: impl Iterator<Item = (u32, &'a Definition)>,
    args: Vec<Bound>,
    context: BindingContext,
) -> Result<(u32, Vec<Bound>, Vec<Column>)> {
    let (call, columns, _) = bind_resolved(name, candidates, args, context, CallSite::Procedure)?;
    let Kind::SqlCall(call, args) = call.kind else {
        unreachable!()
    };
    Ok((call.oid, args, columns))
}

fn bind_resolved<'a>(
    name: &str,
    candidates: impl Iterator<Item = (u32, &'a Definition)>,
    args: Vec<Bound>,
    context: BindingContext,
    site: CallSite,
) -> Result<(Bound, Vec<Column>, bool)> {
    let from = matches!(site, CallSite::From);
    let procedure = matches!(site, CallSite::Procedure);
    let kind = if procedure { "procedure" } else { "function" };
    let explicit = name.starts_with("\0variadic.");
    let name = name.strip_prefix("\0variadic.").unwrap_or(name);
    let missing = || {
        let types = args
            .iter()
            .map(|a| {
                context.enums.map_or_else(
                    || a.ty.display_name().to_owned(),
                    |e| super::base::name(a.ty, e),
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        SqlError::new("42883",format!("{kind} {name}({types}) does not exist"))
            .hint(format!("No {kind} matches the given name and argument types. You might need to add explicit type casts."))
    };
    let composite_arg = |arg: &Bound, target: Type| {
        let (Kind::Row(fields), Type::Composite(id)) = (&arg.kind, target) else {
            return false;
        };
        context.enums.is_some_and(|r| {
            (r.base.tables.get(&arg.label) == Some(&id)
                || r.base
                    .row_types
                    .get(&arg.label)
                    .is_some_and(|&(_, ty)| ty == id))
                && r.base.composites.get(&id).is_some_and(|descriptor| {
                    fields
                        .iter()
                        .map(|f| (&f.label, f.ty))
                        .eq(descriptor.iter().map(|(n, t)| (n, *t)))
                })
        })
    };
    let actual: Vec<_> = args.iter().map(|a| a.ty).collect();
    let mut matches = Vec::new();
    let mut best = 0;
    for (oid, d) in candidates {
        let expand = d.sql.as_ref().is_some_and(|s| s.variadic) && !explicit;
        if explicit && !d.sql.as_ref().is_some_and(|s| s.variadic) {
            continue;
        }
        let full;
        let signature = if let Some(sig) = d
            .sql
            .as_ref()
            .filter(|s| procedure && s.procedure && !s.outputs.is_empty())
        {
            full = sig.call_signature();
            Some(&full)
        } else {
            d.sql.as_ref()
        };
        let expanded;
        let signature = if expand {
            let Some(sig) = signature.and_then(|s| s.expand(args.len())) else {
                continue;
            };
            expanded = sig;
            Some(&expanded)
        } else {
            signature
        };
        let types = signature.map_or_else(Vec::new, Signature::types);
        if args.len() > types.len()
            || types.len() - args.len() > signature.map_or(0, |s| s.literals.len())
            || (types.contains(&Type::AnyEnum)
                && !args.iter().zip(&types).any(|(arg, t)| {
                    matches!(t, Type::AnyEnum | Type::AnyElement) && matches!(arg.ty, Type::Enum(_))
                }))
            || signature.is_some_and(|sig| {
                sig.polymorphic()
                    && sig
                        .specialize(&actual, context.enums)
                        .is_err_and(|err| err.code == "42883")
            })
            || !args.iter().zip(&types).all(|(a, t)| {
                polymorphic(*t)
                    || implicit(a.ty, *t)
                    || composite_arg(a, *t)
                    || context
                        .enums
                        .and_then(|e| e.base.find(a.ty, *t))
                        .is_some_and(|(_, c)| c.implicit)
            })
        {
            continue;
        }
        let exact = args.iter().zip(&types).filter(|(a, t)| a.ty == **t).count();
        if exact > best {
            best = exact;
            matches.clear();
        }
        if exact == best {
            matches.push((oid, d, types));
        }
    }
    if !explicit {
        // Non-variadic functions win over identical expanded signatures.
        let fixed: Vec<_> = matches
            .iter()
            .filter(|(_, d, _)| !d.sql.as_ref().is_some_and(|s| s.variadic))
            .map(|(_, _, t)| t.clone())
            .collect();
        matches
            .retain(|(_, d, t)| !d.sql.as_ref().is_some_and(|s| s.variadic) || !fixed.contains(t));
    }
    // PostgreSQL biases an unknown literal toward the string category.
    for (index, arg) in args.iter().enumerate() {
        if arg.ty == Type::Unknown && matches.iter().any(|(_, _, t)| t[index] == Type::Text) {
            matches.retain(|(_, _, t)| t[index] == Type::Text);
        }
    }
    if matches.len() > 1 {
        let mut known = args.iter().map(|a| a.ty).filter(|t| *t != Type::Unknown);
        if let Some(first) = known.next() {
            if known.all(|t| t == first) {
                let compatible = |types: &[Type]| {
                    args.iter()
                        .zip(types)
                        .all(|(arg, t)| arg.ty != Type::Unknown || implicit(first, *t))
                };
                if matches.iter().filter(|(_, _, t)| compatible(t)).count() == 1 {
                    matches.retain(|(_, _, t)| compatible(t));
                }
            }
        }
    }
    if matches.len() > 1 {
        return Err(SqlError::new(
            "42725",
            format!("{kind} {name} is not unique"),
        ));
    }
    let (oid, definition, _) = matches.pop().ok_or_else(missing)?;
    let Some(sql) = &definition.sql else {
        return Err(SqlError::new(
            "0A000",
            "trigger functions can only be called as triggers",
        ));
    };
    if sql.procedure != procedure {
        let types = actual
            .iter()
            .map(|t| t.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        let signature = format!("{name}({types})");
        return Err(if procedure {
            SqlError::new("42809", format!("{signature} is not a procedure"))
                .hint("To call a function, use SELECT.")
        } else {
            SqlError::new("42809", format!("{signature} is a procedure"))
                .hint("To call a procedure, use CALL.")
        });
    }
    if sql.setof && !from {
        return Err(SqlError::new(
            "0A000",
            "set-returning function requires a FROM source",
        ));
    }
    let mut args = args;
    if !sql.literals.is_empty() {
        let used = sql.args.len() - args.len();
        args.extend(
            sql.literals[sql.literals.len() - used..]
                .iter()
                .map(|text| Bound {
                    kind: Kind::Literal(Value::Text(text.clone())),
                    ty: Type::Unknown,
                    label: String::new(),
                }),
        );
    }
    let full;
    let mut out_indices = BTreeSet::new();
    let sql = if procedure && !sql.outputs.is_empty() {
        for (i, (_, _, mode)) in sql.declared_args().iter().enumerate() {
            if *mode == b'o' {
                out_indices.insert(i);
            }
        }
        full = sql.call_signature();
        &full
    } else {
        sql
    };
    let (args, actual) = if sql.variadic && !explicit {
        let packed = sql.pack(args, context)?;
        let types = packed.iter().map(|a| a.ty).collect();
        (packed, types)
    } else {
        (args, actual)
    };
    let mut arg_types = Vec::new();
    let specialized;
    let sql = if sql.polymorphic() {
        arg_types = actual;
        specialized = sql.specialize(&arg_types, context.enums)?;
        &specialized
    } else {
        sql
    };
    let mut values = Vec::new();
    for (i, (arg, (_, target))) in args.into_iter().zip(&sql.args).enumerate() {
        // OUT placeholders are type checked during resolution but are not
        // evaluated, even if their expression would raise an error.
        if out_indices.contains(&i) {
            continue;
        }
        if composite_arg(&arg, *target) {
            values.push(arg)
        } else {
            values.push(bind::coerce_with_context(arg, *target, context)?);
        }
    }
    let call = Call {
        oid,
        arg_types,
        volatile: sql.volatility == b'v',
    };
    let columns = if from || procedure && !sql.outputs.is_empty() {
        sql.output_columns()?
    } else {
        Vec::new()
    };
    Ok((
        Bound {
            kind: Kind::SqlCall(Box::new(call), values),
            // A table SELECT always produces a row, even for a single NULL field.
            ty: if sql.setof { Type::Record } else { sql.result },
            label: definition.name.clone(),
        },
        columns,
        sql.setof,
    ))
}

pub(super) fn domain_equality(
    left: &Value,
    lt: Type,
    right: &Value,
    rt: Type,
    context: EvaluationContext,
) -> Result<Option<Value>> {
    if lt != rt || !matches!(lt, Type::Domain(_)) {
        return Ok(None);
    }
    let Some(oid) = context
        .routines
        .and_then(|r| r.equalities.get(&(lt.oid() as u32)))
    else {
        return Ok(None);
    };
    let call = Call {
        oid: *oid,
        arg_types: Vec::new(),
        volatile: true,
    };
    call.invoke(&[left.clone(), right.clone()], context)
        .map(Some)
}

impl Call {
    pub(super) fn uuid_check(
        oid: u32,
        value: &Value,
        mut context: EvaluationContext,
    ) -> Result<Value> {
        if context.sql_depth >= 9 {
            return Err(SqlError::new(
                "54000",
                "domain check nesting limit exceeded",
            ));
        }
        context.sql_depth += 1;
        Self {
            oid,
            arg_types: vec![Type::Uuid],
            volatile: true,
        }
        .invoke(std::slice::from_ref(value), context)
    }
    pub(super) fn hash(oid: u32, ty: Type) -> Self {
        Self {
            oid,
            arg_types: vec![ty, Type::Int8],
            volatile: false,
        }
    }
    pub(super) fn invoke(&self, values: &[Value], context: EvaluationContext) -> Result<Value> {
        // The outer call is already bound to a catalog identity. Do not allow a
        // nested, precompiled user routine to bypass the maintenance search path.
        let mut context = context;
        if context.restricted {
            if context.sql_calls.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "nested user routines during maintenance are unsupported",
                ));
            }
            context.search_path = super::SearchPath::Empty;
        }
        let missing = || SqlError::new("42704", "SQL function identity no longer exists");
        let definition = context
            .routines
            .and_then(|r| r.definitions.get(&self.oid))
            .ok_or_else(missing)?;
        if let Some(role) = context.role_oid {
            if context
                .relations
                .and_then(|r| r.restricted.get(&self.oid))
                .is_some_and(|roles| !roles.contains(&role))
            {
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for function {}", definition.name),
                ));
            }
        }
        let sql = definition.sql.as_ref().ok_or_else(missing)?;
        if sql.strict && values.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        if sql.internal
            || (sql.module.is_some()
                && matches!(
                    definition.body.as_str(),
                    "widget_in" | "widget_out" | "int44in" | "int44out"
                ))
        {
            return super::base::invoke(&definition.body, sql, values, context);
        }
        if sql.module.is_some() {
            return super::regress_module::invoke(&definition.body, sql, values, context);
        }
        let registry = context.routines.ok_or_else(missing)?;
        if let Some(program) = registry.portals.get().and_then(|p| p.get(&self.oid)) {
            return program.invoke(values, context);
        }
        let specialized;
        let program = if sql.polymorphic() {
            specialized = sql.specialize(&self.arg_types, context.enums)?.compile(
                &definition.body,
                registry,
                context.enums,
            )?;
            &specialized
        } else if let Some(program) = registry
            .programs
            .get()
            .and_then(|programs| programs.get(&self.oid))
        {
            program
        } else if definition.scalar_lookup()?.is_some()
            || parser::local_sql::compile(definition)?.is_some()
            || parser::local_sql::notice_loop(definition)?.is_some()
            || parser::local_sql::Formatted::parse(definition)?.is_some()
            || definition.return_from()?.is_some()
        {
            return Err(SqlError::new(
                "0A000",
                "a relation-reading RETURN requires a standalone function call",
            ));
        } else if definition.ddl_block()?.is_some()
            || parser::function::index_ddl(definition)?.is_some()
        {
            return Err(SqlError::new(
                "0A000",
                "DDL function requires a standalone SELECT or a writable domain check",
            ));
        } else {
            return Err(missing());
        };
        // Bound total work as well as nesting for functions with many recursive branches.
        let calls = AtomicUsize::new(0);
        let count = context.sql_calls.unwrap_or(&calls);
        if count.fetch_add(1, Ordering::Relaxed) >= 4096 {
            return Err(SqlError::new("54000", "SQL function call limit exceeded"));
        }
        let context = EvaluationContext {
            sql_calls: Some(count),
            ..context
        };
        if let Some(fold) = &program.fold {
            let mut row = values.to_vec();
            row.push(fold.evaluate(values, context)?);
            return bind::evaluate(&program.value, &row, values, context);
        }
        if let Some(block) = &program.block {
            let slots = block.execute(values, context)?;
            return bind::evaluate(&program.value, &slots, values, context);
        }
        // Named parameters and $n reference the same once-evaluated argument list.
        if let Some((template, arg)) = &program.notice {
            let val = bind::evaluate(arg, values, values, context)?;
            let text = match &val {
                Value::Null => "<NULL>",
                Value::Text(t) => t,
                _ => return Err(SqlError::new("42804", "expected text notice argument")),
            };
            if let Some(tx) = context.txid {
                tx.notice(&template.replacen('%', text, 1))?;
            }
        }
        if let Some(discard) = &program.discard {
            context.check_timeout()?;
            bind::evaluate(discard, values, values, context)?;
        }
        if !program.execute_into {
            return bind::evaluate(&program.value, values, values, context);
        }
        if context.restricted {
            return Err(SqlError::new(
                "0A000",
                "dynamic SQL during maintenance is unsupported",
            ));
        }
        let execute = || {
            context.check_timeout()?;
            let command = bind::evaluate(&program.value, values, values, context)?;
            let Value::Text(command) = command else {
                return Err(SqlError::new(
                    "22004",
                    "query string argument of EXECUTE is null",
                ));
            };
            let expr = parser::function::dynamic_select(&command, context.search_path)?;
            let bound = bind::bind_with_context(&expr, &[], BindingContext::from(context))?;
            let value = bind::evaluate(&bound, &[], &[], context)?;
            Ok(value
                .wire_with_context(context)
                .map_or(Value::Null, Value::Text))
        };
        match execute() {
            // Catch data exceptions, never turn feature or resource limits into success.
            Err(error) if error.code.starts_with("22") => Ok(Value::Text(error.message)),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sql::{Catalog, run};

    #[test]
    fn stored_sql_functions_are_revalidated() {
        let mut catalog = Catalog::default();
        run(
            "CREATE FUNCTION plus(a int,b int) RETURNS int LANGUAGE SQL AS 'SELECT a + b'",
            &mut catalog,
        )
        .unwrap();
        for (path, value) in [
            ("/body", serde_json::json!("DELETE FROM samples")),
            ("/sql/parallel", serde_json::json!(0)),
            ("/sql/volatility", serde_json::json!(0)),
            ("/sql/args/0/0", serde_json::json!("b")),
            ("/sql/result", serde_json::json!("Text")),
        ] {
            let mut json = serde_json::to_value(&catalog).unwrap();
            let entry = json["routines"]["definitions"]
                .as_object_mut()
                .unwrap()
                .values_mut()
                .next()
                .unwrap();
            *entry.pointer_mut(path).unwrap() = value;
            let bad: Catalog = serde_json::from_value(json).unwrap();
            assert!(bad.validate().is_err(), "{path}");
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Comparison {
    pub name: String,
    pub function: String,
    pub commutator: u32,
    pub negator: u32,
}

impl Definition {
    pub(super) fn ddl_block(&self) -> Result<Option<DdlBlock>> {
        let Some(sig) = &self.sql else {
            return Ok(None);
        };
        if !sig.plpgsql
            || sig.result != Type::Bool
            || sig.setof
            || !sig.outputs.is_empty()
            || sig.volatility != b'v'
            || sig.internal
            || sig.variadic
            || sig.return_body
            || sig.module.is_some()
            || sig.polymorphic()
        {
            return Ok(None);
        }
        let block = parser::function::ddl_block(self)?;
        if let Some(ddl) = &block {
            sig.input_columns()?;
            if matches!(ddl.action, DdlAction::AlterColumnType)
                && sig.args.iter().any(|arg| arg.0.is_some())
            {
                return Err(SqlError::new(
                    "0A000",
                    "named arguments in ALTER TABLE routines are unsupported",
                ));
            }
        }
        Ok(block)
    }

    pub(super) fn return_from(&self) -> Result<Option<(parser::Select, Type)>> {
        let Some(sig) = &self.sql else {
            return Ok(None);
        };
        if !sig.plpgsql
            || sig.procedure
            || sig.setof
            || !sig.args.is_empty()
            || !sig.outputs.is_empty()
            || sig.volatility != b'v'
            || !matches!(
                sig.result,
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Float8 | Type::Bool
            )
        {
            return Ok(None);
        }
        Ok(parser::function::return_from(&self.body)?.map(|q| (q, sig.result)))
    }

    pub(super) fn table_commands(
        &self,
        enums: Option<&super::enums::Registry>,
        path: super::SearchPath,
    ) -> Result<Option<Vec<Statement>>> {
        let Some(sig) = &self.sql else {
            return Ok(None);
        };
        if sig.procedure
            || sig.internal
            || sig.module.is_some()
            || sig.result != Type::Void
            || sig.setof
            || !sig.args.is_empty()
            || sig.volatility != b'v'
            || sig.return_body
        {
            return Ok(None);
        }
        if sig.plpgsql {
            return parser::function::insert_block(&self.body, enums, path);
        }
        let stmt = parser::parse_with_path(&self.body, enums, path)?;
        if matches!(&stmt, Statement::Select(_)) {
            return Ok(None);
        }
        if matches!(&stmt,Statement::CreateAs(name,_,_,opts,_) if name.schema.is_none()&&!opts.explain)
        {
            return Ok(Some(vec![stmt]));
        }
        Err(SqlError::new(
            "0A000",
            "SQL void functions require a single CREATE TABLE AS command",
        ))
    }
}
