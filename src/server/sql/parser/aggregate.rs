use super::support_function::{resolve, signature};
use super::*;
use crate::sql::{SearchPath, engine::Catalog};

pub(super) fn builtin_name(name: &str) -> bool {
    matches!(
        name,
        "count"
            | "sum"
            | "avg"
            | "variance"
            | "var_samp"
            | "var_pop"
            | "stddev"
            | "stddev_samp"
            | "stddev_pop"
            | "bool_or"
            | "bool_and"
            | "every"
            | "min"
            | "max"
            | "array_agg"
            | "range_agg"
            | "range_intersect_agg"
            | "string_agg"
            | "json_agg"
    )
}

#[derive(Clone, Debug)]
pub enum Ddl {
    Create(RelationName, Vec<Type>, Box<Options>, bool),
    Drop(RelationName, Vec<Type>),
    Comment(RelationName, Vec<Type>),
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    state: Option<Type>,
    transition: Option<RelationName>,
    final_fn: Option<RelationName>,
    init: Option<String>,
    moving: Option<Type>,
    forward: Option<RelationName>,
    inverse: Option<RelationName>,
    combine: Option<RelationName>,
    serialize: Option<RelationName>,
    deserialize: Option<RelationName>,
    legacy_missing: bool,
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "user-defined aggregates are not supported")
}

fn invalid(msg: impl Into<String>) -> SqlError {
    SqlError::new("42P13", msg)
}

impl Parser<'_> {
    fn aggregate_type(&mut self) -> Result<Type> {
        if self.eat("internal") {
            return Ok(Type::Internal);
        }
        if matches!(self.tokens.get(self.cursor).map(|t| &t.kind), Some(TokenKind::Quoted(s)) if s == "any")
        {
            self.cursor += 1;
            return Ok(Type::Any);
        }
        self.datatype()
    }

    fn aggregate_inputs(&mut self) -> Result<Vec<Type>> {
        let mut args = vec![];
        if !self.eat("*") {
            loop {
                if args.len() == crate::sql::routines::MAX_ARGS {
                    return Err(SqlError::new("54000", "too many aggregate arguments"));
                }
                if self.is("variadic") || self.is("order") {
                    return Err(unsupported());
                }
                args.push(self.aggregate_type()?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        Ok(args)
    }

    pub(super) fn create_aggregate(&mut self, replace: bool) -> Result<Statement> {
        let name = self.relation_name()?;
        self.expect("(")?;
        let next = self.tokens.get(self.cursor + 1).map(|t| &t.kind);
        let legacy = matches!(next, Some(TokenKind::Symbol(s)) if s == "=");
        let mut input = if legacy {
            None
        } else {
            let args = self.aggregate_inputs()?;
            self.expect("(")?;
            Some(args)
        };
        let mut opts = Options::default();
        loop {
            let option = self.identifier()?;
            self.expect("=")?;
            match option.as_str() {
                "basetype" if legacy => {
                    let current = self.tokens.get(self.cursor).map(|t| &t.kind);
                    let any = matches!(current, Some(TokenKind::String(s)) if s.eq_ignore_ascii_case("any"));
                    input = Some(if self.eat("any") {
                        vec![]
                    } else if any {
                        self.cursor += 1;
                        vec![]
                    } else {
                        vec![self.aggregate_type()?]
                    });
                }
                "stype" | "stype1" => opts.state = Some(self.aggregate_type()?),
                "sfunc" | "sfunc1" => opts.transition = Some(self.relation_name()?),
                "finalfunc" => opts.final_fn = Some(self.relation_name()?),
                "initcond" | "initcond1" => opts.init = Some(self.string_literal()?),
                "mstype" => opts.moving = Some(self.aggregate_type()?),
                "msfunc" => opts.forward = Some(self.relation_name()?),
                "minvfunc" => opts.inverse = Some(self.relation_name()?),
                "combinefunc" => opts.combine = Some(self.relation_name()?),
                "serialfunc" => opts.serialize = Some(self.relation_name()?),
                "deserialfunc" => opts.deserialize = Some(self.relation_name()?),
                "parallel" => {
                    if !matches!(
                        self.identifier()?.as_str(),
                        "safe" | "restricted" | "unsafe"
                    ) {
                        return Err(SqlError::new(
                            "42601",
                            "parameter \"parallel\" must be SAFE, RESTRICTED, or UNSAFE",
                        ));
                    }
                }
                other if other.chars().any(char::is_uppercase) => {
                    self.warnings.push(SqlError::new(
                        "42601",
                        format!("aggregate attribute \"{other}\" not recognized"),
                    ));
                    match self.tokens.get(self.cursor).map(|t| &t.kind) {
                        Some(
                            TokenKind::Word(_)
                            | TokenKind::Quoted(_)
                            | TokenKind::String(_)
                            | TokenKind::Number(_),
                        ) => self.cursor += 1,
                        _ => return Err(unsupported()),
                    }
                }
                _ => return Err(unsupported()),
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        opts.legacy_missing = input.is_none();
        Ok(Statement::AggregateDdl(Box::new(Ddl::Create(
            name,
            input.unwrap_or_default(),
            Box::new(opts),
            replace,
        ))))
    }

    pub(super) fn comment_aggregate(&mut self) -> Result<Statement> {
        let name = self.relation_name()?;
        self.expect("(")?;
        let args = self.aggregate_inputs()?;
        self.expect("is")?;
        if !self.eat("null") {
            self.string_literal()?;
        }
        Ok(Statement::AggregateDdl(Box::new(Ddl::Comment(name, args))))
    }

    pub(super) fn drop_aggregate(&mut self) -> Result<Statement> {
        if self.is("if") {
            return Err(unsupported());
        }
        let name = self.relation_name()?;
        self.expect("(")?;
        let args = self.aggregate_inputs()?;
        if !self.eat("cascade") {
            self.eat("restrict");
        }
        Ok(Statement::AggregateDdl(Box::new(Ddl::Drop(name, args))))
    }
}

struct Function {
    result: i32,
    strict: Option<bool>,
}
impl Function {
    fn check(&self, kind: &str, name: &RelationName, expected: Type) -> Result<()> {
        if self.result != expected.oid() {
            return Err(SqlError::new(
                "42804",
                format!(
                    "return type of {kind} function {name} is not {}",
                    expected.display_name()
                ),
            ));
        }
        Ok(())
    }
}

fn support(
    catalog: &Catalog,
    path: SearchPath,
    name: &RelationName,
    args: &[Type],
) -> Result<Function> {
    if name.catalog_visible() {
        if let Some((result, strict)) = crate::sql::aggregate_catalog::support(&name.name, args) {
            return Ok(Function {
                result: result as i32,
                strict: Some(strict),
            });
        }
    }
    if let Some(ty) = resolve(catalog, path, name, args)? {
        let strict = if name.catalog_visible()
            && super::support_function::builtin_result(&name.name, args).is_some()
        {
            match name.name.as_str() {
                "int4pl" | "int8pl" | "int4inc" | "float8pl" | "float8mi" => Some(true),
                _ => None,
            }
        } else {
            let schema = catalog.function_schema(name, path)?;
            catalog
                .function_oid(&schema, &name.name, args)
                .and_then(|id| {
                    catalog.routine_registry().definitions[&id]
                        .sql
                        .as_ref()
                        .map(|s| s.strict)
                })
        };
        return Ok(Function {
            result: ty.oid(),
            strict,
        });
    }
    if name.schema.is_none() && path == SearchPath::Public
        || name.schema.as_deref() == Some("public")
    {
        let mut candidates = catalog
            .routine_registry()
            .named("public", &name.name)
            .filter_map(|(_, d)| {
                let sql = d.sql.as_ref()?;
                if sql.setof || sql.args.len() != args.len() {
                    return None;
                }
                let specialized = sql.specialize(args, Some(catalog.enum_types())).ok()?;
                specialized
                    .args
                    .iter()
                    .zip(args)
                    .all(|((_, target), actual)| {
                        target == actual
                            || matches!(
                                (actual, target),
                                (Type::Int4, Type::Int8) | (Type::Int2, Type::Int4 | Type::Int8)
                            )
                    })
                    .then_some(specialized)
            });
        if let (Some(sql), None) = (candidates.next(), candidates.next()) {
            let types = sql.args.iter().map(|a| a.1).collect::<Vec<_>>();
            if args != types {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "function {} requires run-time type coercion",
                        signature(catalog, name, &types)
                    ),
                ));
            }
            return Ok(Function {
                result: sql.result.oid(),
                strict: Some(sql.strict),
            });
        }
    }
    Err(SqlError::new(
        "42883",
        format!("function {} does not exist", signature(catalog, name, args)),
    ))
}

impl Options {
    fn validate(&self, catalog: &Catalog, path: SearchPath, input: &[Type]) -> Result<()> {
        let state = self
            .state
            .ok_or_else(|| invalid("aggregate stype must be specified"))?;
        let transition = self
            .transition
            .as_ref()
            .ok_or_else(|| invalid("aggregate sfunc must be specified"))?;
        for (name, present) in [
            ("msfunc", self.forward.is_some()),
            ("minvfunc", self.inverse.is_some()),
        ] {
            if self.moving.is_some() != present {
                return Err(invalid(if present {
                    format!("aggregate {name} must not be specified without mstype")
                } else {
                    format!("aggregate {name} must be specified when mstype is specified")
                }));
            }
        }
        if self.legacy_missing {
            return Err(invalid("aggregate input type must be specified"));
        }
        match (&self.serialize, &self.deserialize) {
            (None, None) => {}
            (Some(_), Some(_)) => {
                if state != Type::Internal {
                    return Err(invalid(
                        "serialization functions may be specified only when the aggregate transition data type is internal",
                    ));
                }
            }
            _ => {
                return Err(invalid(
                    "must specify both or neither of serialization and deserialization functions",
                ));
            }
        }
        let lookup = |name: &RelationName, args: &[Type]| support(catalog, path, name, args);
        let check_transition = |ty: Type, func: &RelationName, init: bool| {
            let mut args = vec![ty];
            args.extend_from_slice(input);
            let f = lookup(func, &args)?;
            f.check("transition", func, ty)?;
            if f.strict == Some(true) && !init && input.first() != Some(&ty) {
                return Err(invalid(
                    "must not omit initial value when transition function is strict and transition type is not compatible with input type",
                ));
            }
            Ok((args, f.strict))
        };
        check_transition(state, transition, self.init.is_some())?;
        if let (Some(ty), Some(forward), Some(inverse)) =
            (self.moving, &self.forward, &self.inverse)
        {
            let (args, strict) = check_transition(ty, forward, false)?;
            let f = lookup(inverse, &args)?;
            f.check("inverse transition", inverse, ty)?;
            if strict.zip(f.strict).is_some_and(|(a, b)| a != b) {
                return Err(invalid(
                    "strictness of aggregate's forward and inverse transition functions must match",
                ));
            }
        }
        if let Some(name) = &self.final_fn {
            lookup(name, &[state])?;
        }
        if let Some(name) = &self.combine {
            lookup(name, &[state, state])?.check("combine", name, state)?;
        }
        if let (Some(s), Some(d)) = (&self.serialize, &self.deserialize) {
            lookup(s, &[state])?.check("serialization", s, Type::Bytea)?;
            lookup(d, &[Type::Bytea, state])?.check("deserialization", d, state)?;
        }
        Ok(())
    }
}

impl Ddl {
    pub(in crate::sql) fn diagnose(&self, catalog: &Catalog, path: SearchPath) -> SqlError {
        self.validate(catalog, path)
            .err()
            .unwrap_or_else(unsupported)
    }

    fn validate(&self, catalog: &Catalog, path: SearchPath) -> Result<()> {
        match self {
            Self::Create(name, args, opts, replace) => {
                let schema = catalog.function_schema(name, path)?;
                opts.validate(catalog, path, args)?;
                if *replace && catalog.function_oid(&schema, &name.name, args).is_some() {
                    return Err(SqlError::new("42809", "cannot change routine kind")
                        .detail(format!("\"{}\" is a function.", name.name)));
                }
                Ok(())
            }
            Self::Drop(name, args) | Self::Comment(name, args) => {
                if resolve(catalog, path, name, args)?.is_some() {
                    return Err(SqlError::new(
                        "42809",
                        format!(
                            "function {} is not an aggregate",
                            signature(catalog, name, args)
                        ),
                    ));
                }
                if name.catalog_visible() && builtin_name(&name.name) {
                    return Err(unsupported());
                }
                let target = if args.is_empty() {
                    format!("{name}(*)")
                } else {
                    signature(catalog, name, args)
                };
                Err(SqlError::new(
                    "42883",
                    format!("aggregate {target} does not exist"),
                ))
            }
        }
    }
}
