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
            | "\0rank"
            | "\0percentile_disc"
            | "range_agg"
            | "range_intersect_agg"
            | "string_agg"
            | "json_agg"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ddl {
    Create(RelationName, Vec<Type>, Box<Options>, bool),
    Drop(RelationName, Vec<Type>),
    Comment(RelationName, Vec<Type>, Option<String>),
    Rename(RelationName, Vec<Type>, String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub(in crate::sql) state: Option<Type>,
    pub(in crate::sql) transition: Option<RelationName>,
    pub(in crate::sql) final_fn: Option<RelationName>,
    pub(in crate::sql) init: Option<String>,
    pub(in crate::sql) moving: Option<Type>,
    pub(in crate::sql) forward: Option<RelationName>,
    pub(in crate::sql) inverse: Option<RelationName>,
    pub(in crate::sql) combine: Option<RelationName>,
    pub(in crate::sql) serialize: Option<RelationName>,
    pub(in crate::sql) deserialize: Option<RelationName>,
    pub(in crate::sql) direct: Option<usize>,
    pub(in crate::sql) hypothetical: bool,
    pub(in crate::sql) variadic: bool,
    pub(in crate::sql) final_extra: bool,
    pub(in crate::sql) final_modify: u8,
    pub(in crate::sql) parallel: u8,
    pub(in crate::sql) space: i32,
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

    fn aggregate_inputs(&mut self, opts: &mut Options) -> Result<Vec<Type>> {
        let mut args = vec![];
        if self.eat("*") {
            self.expect(")")?;
            return Ok(args);
        }
        loop {
            if self.eat("order") {
                self.expect("by")?;
                if opts.direct.replace(args.len()).is_some() {
                    return Err(self.fail("repeated ORDER BY"));
                }
            }
            let variadic = self.eat("variadic");
            // A parameter name is optional. Prefer an actual type, including
            // multi-token types like double precision, over a name.
            let start = self.cursor;
            let ty = match self.aggregate_type() {
                Ok(ty) => ty,
                Err(err) if err.code == "42704" && self.at_identifier() && !self.is("order") => {
                    self.cursor = start;
                    self.identifier()?;
                    self.aggregate_type()?
                }
                Err(err) => return Err(err),
            };
            if variadic
                && !matches!(
                    ty,
                    Type::Array(_) | Type::AnyArray | Type::AnyCompatibleArray | Type::Any
                )
            {
                return Err(invalid("VARIADIC parameter must be an array"));
            }
            if opts.variadic {
                // Variadic direct and ordered arguments share one catalog slot.
                if !variadic || opts.direct != Some(args.len()) || args.last() != Some(&ty) {
                    return Err(invalid(
                        "VARIADIC parameter must be the last input parameter",
                    ));
                }
                self.expect(")")?;
                break;
            }
            if args.len() == crate::sql::routines::MAX_ARGS {
                return Err(SqlError::new("54000", "too many aggregate arguments"));
            }
            opts.variadic = variadic;
            args.push(ty);
            if self.eat(")") {
                break;
            }
            if !self.is("order") {
                self.expect(",")?;
            }
        }
        Ok(args)
    }

    fn aggregate_flag(&mut self) -> Result<bool> {
        if !self.eat("=") || self.eat("true") {
            return Ok(true);
        }
        self.expect("false")?;
        Ok(false)
    }

    pub(super) fn create_aggregate(&mut self, replace: bool) -> Result<Statement> {
        let name = self.relation_name()?;
        self.expect("(")?;
        let next = self.tokens.get(self.cursor + 1).map(|t| &t.kind);
        let legacy = matches!(next, Some(TokenKind::Symbol(s)) if s == "=");
        let mut opts = Options {
            parallel: b'u',
            ..Options::default()
        };
        let mut input = if legacy {
            None
        } else {
            let args = self.aggregate_inputs(&mut opts)?;
            self.expect("(")?;
            Some(args)
        };
        opts.final_modify = if opts.direct.is_some() { b'w' } else { b'r' };
        loop {
            let option = self.identifier()?;
            if !matches!(option.as_str(), "hypothetical" | "finalfunc_extra") {
                self.expect("=")?;
            }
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
                "sspace" => {
                    opts.space = i32::try_from(self.sequence_integer()?)
                        .map_err(|_| SqlError::new("22003", "integer out of range"))?
                }
                "hypothetical" => opts.hypothetical = self.aggregate_flag()?,
                "finalfunc_extra" => opts.final_extra = self.aggregate_flag()?,
                "finalfunc_modify" => {
                    opts.final_modify = match self.identifier()?.as_str() {
                        "read_only" => b'r',
                        "shareable" => b's',
                        "read_write" => b'w',
                        _ => {
                            return Err(SqlError::new(
                                "42601",
                                r#"parameter "finalfunc_modify" must be READ_ONLY, SHAREABLE, or READ_WRITE"#,
                            ));
                        }
                    }
                }
                "parallel" => {
                    opts.parallel = match self.identifier()?.as_str() {
                        "safe" => b's',
                        "restricted" => b'r',
                        "unsafe" => b'u',
                        _ => {
                            return Err(SqlError::new(
                                "42601",
                                r#"parameter "parallel" must be SAFE, RESTRICTED, or UNSAFE"#,
                            ));
                        }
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
        let args = self.aggregate_inputs(&mut Options::default())?;
        self.expect("is")?;
        let text = if self.eat("null") {
            None
        } else {
            Some(self.string_literal()?)
        };
        Ok(Statement::AggregateDdl(Box::new(Ddl::Comment(
            name, args, text,
        ))))
    }

    pub(super) fn rename_aggregate(&mut self) -> Result<Statement> {
        let name = self.relation_name()?;
        self.expect("(")?;
        let args = self.aggregate_inputs(&mut Options::default())?;
        self.expect("rename")?;
        self.expect("to")?;
        Ok(Statement::AggregateDdl(Box::new(Ddl::Rename(
            name,
            args,
            self.identifier()?,
        ))))
    }

    pub(super) fn drop_aggregate(&mut self) -> Result<Statement> {
        if self.is("if") {
            return Err(unsupported());
        }
        let name = self.relation_name()?;
        self.expect("(")?;
        let args = self.aggregate_inputs(&mut Options::default())?;
        if !self.eat("cascade") {
            self.eat("restrict");
        }
        Ok(Statement::AggregateDdl(Box::new(Ddl::Drop(name, args))))
    }
}

struct Function {
    result: Type,
    strict: Option<bool>,
}
impl Function {
    fn check(&self, kind: &str, name: &RelationName, expected: Type) -> Result<()> {
        if self.result.oid() != expected.oid() {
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
        use Type::*;
        let builtin = match (name.name.as_str(), args) {
            ("numeric_add", [Numeric, Numeric]) => Some((Numeric, true)),
            ("numeric_out", [Numeric]) => Some((Cstring, true)),
            ("ordered_set_transition" | "ordered_set_transition_multi", [Internal, _]) => {
                Some((Internal, false))
            }
            ("percentile_disc_final", [Internal, Float8, ty]) => Some((*ty, false)),
            ("rank_final", [Internal, Any]) => Some((Int8, false)),
            _ => None,
        };
        if let Some((result, strict)) = builtin {
            return Ok(Function {
                result,
                strict: Some(strict),
            });
        }
        if let Some((oid, strict)) = crate::sql::aggregate_catalog::support(&name.name, args) {
            let result = args
                .iter()
                .copied()
                .chain([Internal, AnyArray, AnyRange, AnyMultiRange, Numeric, Bytea])
                .chain(crate::sql::functions::input_functions().map(|(ty, _)| ty))
                .find(|ty| ty.oid() as u32 == oid)
                .ok_or_else(unsupported)?;
            return Ok(Function {
                result,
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
        return Ok(Function { result: ty, strict });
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
                result: sql.result,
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
    fn validate(&self, catalog: &Catalog, path: SearchPath, input: &[Type]) -> Result<Type> {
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
        let direct = self.direct.unwrap_or(0);
        if direct > input.len()
            || self.direct == Some(input.len()) && (!self.variadic || input.is_empty())
        {
            return Err(invalid("invalid number of aggregate direct arguments"));
        }
        if self.direct.is_some() && self.variadic && input.last() != Some(&Type::Any) {
            return Err(SqlError::new(
                "0A000",
                "a variadic ordered-set aggregate must use VARIADIC type ANY",
            ));
        }
        if self.hypothetical {
            if self.direct.is_none() {
                return Err(invalid("only ordered-set aggregates can be hypothetical"));
            }
            let n = input.len() - direct;
            if n != 0
                && (self.variadic || direct < n || input[direct - n..direct] != input[direct..])
            {
                return Err(invalid(
                    "a hypothetical-set aggregate must have direct arguments matching its aggregated arguments",
                ));
            }
        }
        let aggregated = if self.direct == Some(input.len()) {
            &input[direct - 1..]
        } else {
            &input[direct..]
        };
        let lookup = |name: &RelationName, args: &[Type]| support(catalog, path, name, args);
        let check_transition = |ty: Type, func: &RelationName, init: bool| {
            let mut args = vec![ty];
            args.extend_from_slice(aggregated);
            let f = lookup(func, &args)?;
            f.check("transition", func, ty)?;
            if f.strict == Some(true) && !init && aggregated.first() != Some(&ty) {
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
        let result = if let Some(name) = &self.final_fn {
            let mut args = vec![state];
            args.extend_from_slice(if self.final_extra {
                input
            } else {
                &input[..direct]
            });
            let f = lookup(name, &args)?;
            if self.final_extra && f.strict == Some(true) {
                return Err(invalid(
                    "final function with extra arguments must not be declared STRICT",
                ));
            }
            f.result
        } else {
            state
        };
        if let Some(name) = &self.combine {
            lookup(name, &[state, state])?.check("combine", name, state)?;
        }
        if let (Some(s), Some(d)) = (&self.serialize, &self.deserialize) {
            lookup(s, &[state])?.check("serialization", s, Type::Bytea)?;
            lookup(d, &[Type::Bytea, state])?.check("deserialization", d, state)?;
        }
        Ok(result)
    }
}

impl Ddl {
    pub(in crate::sql) fn diagnose(&self, catalog: &Catalog, path: SearchPath) -> SqlError {
        self.validate(catalog, path)
            .err()
            .unwrap_or_else(unsupported)
    }

    pub(in crate::sql) fn validate(&self, catalog: &Catalog, path: SearchPath) -> Result<Type> {
        match self {
            Self::Create(name, args, opts, replace) => {
                let schema = catalog.function_schema(name, path)?;
                let result = opts.validate(catalog, path, args)?;
                if *replace && catalog.function_oid(&schema, &name.name, args).is_some() {
                    return Err(SqlError::new("42809", "cannot change routine kind")
                        .detail(format!("\"{}\" is a function.", name.name)));
                }
                Ok(result)
            }
            Self::Drop(name, args) | Self::Rename(name, args, _) | Self::Comment(name, args, _) => {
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

#[cfg(test)]
mod aggregate_signatures {
    use super::*;

    fn ddl(sql: &str) -> Ddl {
        let Statement::AggregateDdl(ddl) = parse(sql).unwrap() else {
            panic!("expected aggregate definition")
        };
        *ddl
    }

    #[test]
    fn ordered_inputs_and_options() {
        let command = ddl(
            "CREATE AGGREGATE quantile(double precision ORDER BY anyelement) (stype=internal, sfunc=ordered_set_transition, finalfunc=percentile_disc_final, finalfunc_extra=true, finalfunc_modify=read_write)",
        );
        assert_eq!(
            command
                .validate(&Catalog::default(), SearchPath::Public)
                .unwrap(),
            Type::AnyElement
        );
        let Ddl::Create(_, args, opts, _) = command else {
            panic!()
        };
        assert_eq!(args, [Type::Float8, Type::AnyElement]);
        assert_eq!(opts.direct, Some(1));
        assert_eq!(opts.final_modify, b'w');
        assert!(opts.final_extra);
        let bytes = serde_json::to_vec(&opts).unwrap();
        assert_eq!(serde_json::from_slice::<Options>(&bytes).unwrap(), *opts);
    }

    #[test]
    fn variadic_identity_and_rename() {
        let command = ddl(
            r#"CREATE AGGREGATE position_in(VARIADIC "any" ORDER BY VARIADIC "any") (stype=internal, sfunc=ordered_set_transition_multi, finalfunc=rank_final, finalfunc_extra, hypothetical)"#,
        );
        assert_eq!(
            command
                .validate(&Catalog::default(), SearchPath::Public)
                .unwrap(),
            Type::Int8
        );
        let Ddl::Create(_, args, opts, _) = command else {
            panic!()
        };
        assert_eq!(args, [Type::Any]);
        assert_eq!(opts.direct, Some(1));
        assert!(opts.variadic && opts.hypothetical);
        let rename = ddl(
            r#"ALTER AGGREGATE position_in(VARIADIC "any" ORDER BY VARIADIC "any") RENAME TO place"#,
        );
        assert!(matches!(rename,Ddl::Rename(_,types,new) if types==args && new=="place"));
        let variadic = ddl(
            "CREATE AGGREGATE smallest(VARIADIC vals anyarray) (stype=anyelement, sfunc=state_fn)",
        );
        assert!(
            matches!(variadic,Ddl::Create(_,types,opts,_) if types==[Type::AnyArray] && opts.variadic)
        );
    }

    #[test]
    fn return_type_and_metadata() {
        let catalog = Catalog::default();
        let validate = |sql| ddl(sql).validate(&catalog, SearchPath::Public);
        assert_eq!(validate("CREATE AGGREGATE mean (sfunc=int4_avg_accum,basetype=int4,stype=_int8,finalfunc=int8_avg,initcond1='{0,0}')").unwrap(),Type::Numeric);
        assert_eq!(validate("CREATE AGGREGATE mean(numeric) (sfunc=numeric_avg_accum,stype=internal,finalfunc=numeric_avg)").unwrap(),Type::Numeric);
        assert_eq!(validate("CREATE AGGREGATE total(numeric) (sfunc=numeric_add,stype=numeric,finalfunc=numeric_out)").unwrap(),Type::Cstring);
        let cmd = ddl(
            "CREATE AGGREGATE total(numeric) (sfunc=numeric_add,stype=numeric,sspace=1024,parallel=restricted)",
        );
        assert!(
            matches!(cmd,Ddl::Create(_,_,opts,_) if opts.space==1024 && opts.parallel==b'r' && opts.final_modify==b'r')
        );
        assert!(
            matches!(ddl("COMMENT ON AGGREGATE total(numeric) IS 'total amount'"),Ddl::Comment(_,_,Some(s)) if s=="total amount")
        );
    }
}
