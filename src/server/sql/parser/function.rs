use super::*;
use crate::sql::routines::{Body, MAX_ARGS, Output, Signature};

fn unique<T>(slot: &mut Option<T>, value: T) -> Result<()> {
    if slot.replace(value).is_some() {
        return Err(SqlError::new(
            "42601",
            "conflicting or redundant function options",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Alter {
    pub kind: RoutineKind,
    pub name: RelationName,
    pub args: Option<Vec<Type>>,
    pub action: AlterAction,
    pub position: usize,
}

#[derive(Clone, Debug)]
pub enum AlterAction {
    Rename(String),
    Strict,
    Volatility(u8),
}

impl Parser<'_> {
    pub(super) fn alter_routine(&mut self) -> Result<Statement> {
        let kind = if self.eat("function") {
            RoutineKind::Function
        } else if self.eat("procedure") {
            RoutineKind::Procedure
        } else {
            self.expect("routine")?;
            RoutineKind::Routine
        };
        let name = self.relation_name()?;
        let args = if self.is("(") {
            Some(
                self.function_arguments()?
                    .into_iter()
                    .map(|(_, ty)| ty)
                    .collect(),
            )
        } else {
            None
        };
        let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
        let action = if self.eat("rename") {
            self.expect("to")?;
            AlterAction::Rename(self.identifier()?)
        } else if self.eat("strict") {
            AlterAction::Strict
        } else if self.eat("volatile") {
            AlterAction::Volatility(b'v')
        } else if self.eat("stable") {
            AlterAction::Volatility(b's')
        } else if self.eat("immutable") {
            AlterAction::Volatility(b'i')
        } else {
            return Err(SqlError::new("0A000", "unsupported routine alteration"));
        };
        Ok(Administration::AlterRoutine(Box::new(Alter {
            kind,
            name,
            args,
            action,
            position,
        }))
        .statement())
    }

    pub(super) fn function_arguments(&mut self) -> Result<Vec<(Option<String>, Type)>> {
        self.parse_arguments(None, &mut false, None, None)
    }

    // Defer allocating a table row type until the staged CREATE. Existing
    // signatures always resolve to the allocated type, including for DROP.
    pub(super) fn argument_type(&mut self, procedure: bool, declaration: bool) -> Result<Type> {
        let start = self.cursor;
        if declaration
            && self.at_identifier()
            && matches!(self.tokens.get(start+3).map(|t|&t.kind), Some(TokenKind::Symbol(s)) if s=="%")
        {
            let table = self.identifier()?;
            self.expect(".")?;
            let column = self.identifier()?;
            self.expect("%")?;
            self.expect("type")?;
            let fields = self
                .enums
                .filter(|_| self.search_path.public_visible(None))
                .and_then(|r| r.row_columns.get(&table))
                .ok_or_else(|| {
                    SqlError::new("42P01", format!("relation \"{table}\" does not exist"))
                })?;
            let (_, ty) = fields.iter().find(|(n, _)| n == &column).ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!("column \"{column}\" of relation \"{table}\" does not exist"),
                )
            })?;
            if !matches!(
                ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Bool
                    | Type::Text
                    | Type::Date
                    | Type::Float4
                    | Type::Float8
            ) {
                return Err(SqlError::new("0A000", "unsupported column type reference"));
            }
            self.warnings.push(SqlError::new(
                "00000",
                format!(
                    "type reference {table}.{column}%TYPE converted to {}",
                    ty.display_name()
                ),
            ));
            return Ok(*ty);
        }
        match self.datatype() {
            Err(err) if err.code == "42704" => {
                let Some(registry) = self.enums else {
                    return Err(err);
                };
                self.cursor = start;
                let name = self.relation_name()?;
                if self.search_path.public_visible(name.schema.as_deref()) {
                    if let Some((_, ty)) = registry.base.row_types.get(&name.name) {
                        return Ok(Type::Composite(*ty));
                    }
                    if (procedure || declaration)
                        && let Some(relation) = registry.row_candidates.get(&name.name)
                    {
                        return Ok(Type::Composite(*relation));
                    }
                }
                Err(err)
            }
            result => result,
        }
    }

    fn routine_modifier(&mut self, ty: Type, start: Option<usize>) -> Result<Type> {
        let Type::Base(id) = ty else { return Ok(ty) };
        if !self.is("(") {
            return Ok(ty);
        }
        let registry = self
            .enums
            .ok_or_else(|| self.fail("missing type registry"))?;
        let name = &registry.definitions[&id].name;
        let message = match registry.base.types.get(&id).and_then(Option::as_ref) {
            None => format!(r#"type modifier cannot be specified for shell type "{name}""#),
            Some(d) if d.support.varchar_mod_in => {
                self.character_length(start.unwrap_or(self.tokens[self.cursor].position), false)?;
                return Ok(ty);
            }
            Some(d) if d.layout == crate::sql::base::Layout::Widget => {
                self.expect("(")?;
                self.numeric_modifier()?;
                return Ok(ty);
            }
            _ => format!(r#"type modifier is not allowed for type "{name}""#),
        };
        let mut error = SqlError::new("42601", message);
        error.position = start;
        Err(error)
    }

    fn parse_arguments(
        &mut self,
        mut outputs: Option<&mut Vec<Output>>,
        variadic: &mut bool,
        mut defaults: Option<&mut Vec<i32>>,
        mut literals: Option<&mut Vec<String>>,
    ) -> Result<Vec<(Option<String>, Type)>> {
        let named = outputs.is_some();
        self.expect("(")?;
        let mut args = Vec::new();
        if !self.eat(")") {
            loop {
                if args.len()
                    + outputs
                        .as_ref()
                        .map_or(0, |o| o.iter().filter(|x| x.input.is_none()).count())
                    >= MAX_ARGS
                {
                    return Err(SqlError::new("54000", "too many function arguments"));
                }
                let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
                if *variadic {
                    if defaults.is_some() {
                        return Err(SqlError::new(
                            "42P13",
                            "VARIADIC parameter must be the last parameter",
                        )
                        .at(position));
                    }
                    return Err(SqlError::new(
                        "42P13",
                        "VARIADIC parameter must be the last input parameter",
                    ));
                }
                let leading = if defaults.is_some()
                    && matches!(self.tokens.get(self.cursor + 1).map(|t|&t.kind),Some(TokenKind::Word(mode)) if matches!(mode.as_str(),"out"|"inout"|"in"|"variadic"))
                {
                    Some(self.identifier()?)
                } else {
                    None
                };
                *variadic = self.eat("variadic");
                if let Some(out) = outputs.as_deref_mut().filter(|_| !*variadic) {
                    let inout = self.eat("inout");
                    if inout || self.eat("out") {
                        if defaults.as_ref().is_some_and(|d| !d.is_empty()) {
                            return Err(SqlError::new("42P13","procedure OUT parameters cannot appear after one with a default value").at(position));
                        }
                        let name = match leading {
                            Some(n) => n,
                            None => self.identifier()?,
                        };
                        let start = self.tokens.get(self.cursor).map(|t| t.position);
                        let ty = self.argument_type(defaults.is_some(), named)?;
                        let ty = self.routine_modifier(ty, start)?;
                        out.push(Output {
                            name: name.clone(),
                            ty,
                            input: inout.then_some(args.len()),
                            before_input: (!inout).then_some(args.len()),
                        });
                        if inout {
                            args.push((Some(name), ty));
                        }
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                        continue;
                    }
                    self.eat("in");
                }
                let has_name = named
                    && matches!(
                        self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                        Some(TokenKind::Word(_) | TokenKind::Quoted(_))
                    );
                let name = if leading.is_some() {
                    leading
                } else if has_name {
                    Some(self.identifier()?)
                } else {
                    None
                };
                args.push((
                    name,
                    if self.eat("record") {
                        Type::Record
                    } else if self.eat("internal") {
                        Type::Internal
                    } else {
                        let start = self.tokens.get(self.cursor).map(|t| t.position);
                        let ty = self.argument_type(defaults.is_some(), named)?;
                        self.routine_modifier(ty, start)?
                    },
                ));
                if let Some(values) = literals.as_deref_mut() {
                    if self.eat("default") || self.eat("=") {
                        let Some(TokenKind::String(text)) =
                            self.tokens.get(self.cursor).map(|t| &t.kind)
                        else {
                            return Err(SqlError::new(
                                "0A000",
                                "expected a string literal default",
                            ));
                        };
                        values.push(text.clone());
                        self.cursor += 1;
                    } else if !values.is_empty() {
                        return Err(SqlError::new(
                            "42P13",
                            "input parameters after one with a default value must also have defaults",
                        ));
                    }
                }
                if let Some(values) = defaults.as_deref_mut() {
                    if self.eat("default") || self.eat("=") {
                        if *variadic || args.last().unwrap().1 != Type::Int4 {
                            return Err(SqlError::new(
                                "0A000",
                                "only integer procedure defaults are supported",
                            ));
                        }
                        let minus = self.eat("-");
                        let Some(TokenKind::Number(n)) =
                            self.tokens.get(self.cursor).map(|t| &t.kind)
                        else {
                            return Err(SqlError::new(
                                "0A000",
                                "expected an integer constant default",
                            ));
                        };
                        let val = format!("{}{}", if minus { "-" } else { "" }, n)
                            .parse::<i32>()
                            .map_err(|_| SqlError::new("22003", "integer default out of range"))?;
                        values.push(val);
                        self.cursor += 1;
                    } else if !values.is_empty() {
                        return Err(SqlError::new(
                            "42P13",
                            "input parameters after one with a default value must also have defaults",
                        ));
                    }
                }
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(args)
    }

    pub(super) fn create_function(&mut self, replace: bool, procedure: bool) -> Result<Statement> {
        let name = self.relation_name()?;
        let argpos = self.tokens.get(self.cursor + 1).map_or(1, |t| t.position);
        let mut outputs = Vec::new();
        let mut variadic = false;
        let mut defaults = Vec::new();
        let mut literals = Vec::new();
        let args = self.parse_arguments(
            Some(&mut outputs),
            &mut variadic,
            procedure.then_some(&mut defaults),
            (!procedure).then_some(&mut literals),
        )?;
        let explicit = self.eat("returns");
        if procedure && explicit {
            return Err(SqlError::new("0A000", "unsupported procedure signature"));
        }
        if !procedure && outputs.is_empty() && !explicit {
            return Err(self.fail("expected RETURNS"));
        }
        let table = explicit && self.eat("table");
        if table {
            if !outputs.is_empty() {
                return Err(SqlError::new(
                    "42601",
                    "OUT and INOUT arguments aren't allowed in TABLE functions",
                ));
            }
            self.expect("(")?;
            loop {
                if outputs.len() == MAX_ARGS {
                    return Err(SqlError::new("54000", "too many function outputs"));
                }
                outputs.push(Output {
                    name: self.identifier()?,
                    ty: self.datatype()?,
                    input: None,
                    before_input: None,
                });
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        let derived = match outputs.as_slice() {
            [] => None,
            [one] => Some(one.ty),
            _ => Some(Type::Record),
        };
        let setof = table || explicit && self.eat("setof");
        let event = !table && explicit && self.eat("event_trigger");
        let mut implicit = None;
        let result = if procedure {
            Some(if outputs.is_empty() {
                Type::Void
            } else {
                Type::Record
            })
        } else if !explicit || table {
            derived
        } else if self.eat("record") {
            Some(Type::Record)
        } else if self.eat("void") {
            Some(Type::Void)
        } else if event || self.eat("trigger") {
            None
        } else {
            let start = self.cursor;
            Some(match self.argument_type(false, true) {
                Ok(ty) => self.routine_modifier(ty, None)?,
                Err(err)
                    if err.code == "42704"
                        && !setof
                        && matches!(args.as_slice(), [(_, Type::Cstring)]) =>
                {
                    self.cursor = start;
                    let ty = self.relation_name()?;
                    if self.is("[") {
                        return Err(SqlError::new(
                            "42704",
                            format!(r#"type "{ty}[]" does not exist"#),
                        ));
                    }
                    if self.is("(") || self.is("%") {
                        return Err(err);
                    }
                    implicit = Some((ty, err));
                    // Resolved on the staged catalog before routine validation.
                    Type::Base(0)
                }
                Err(err) => return Err(err),
            })
        };
        if !procedure && derived.is_some() && derived != result {
            return Err(SqlError::new(
                "42P13",
                "function result type must match OUT parameters",
            ));
        }
        let (mut language, mut body, mut strict, mut volatility, mut parallel) =
            (None, None, None, None, None);
        let mut leakproof = None;
        let mut atomic_targets = None;
        let mut return_body = false;
        let mut symbol = None;
        while self.cursor < self.tokens.len() && !self.is(";") {
            if !procedure && self.eat("begin") {
                self.expect("atomic")?;
                let start = self.tokens[self.cursor - 1].end;
                self.expect("select")?;
                // Defer expression binding until the staged catalog contains
                // any table row types introduced by the function signature.
                while self.cursor < self.tokens.len() && !self.is(";") {
                    self.cursor += 1;
                }
                self.expect(";")?;
                let end = self.tokens[self.cursor - 1].position - 1;
                self.expect("end")?;
                unique(
                    &mut body,
                    self.source[start..end].iter().collect::<String>(),
                )?;
                if language.is_none() {
                    language = Some("sql".into());
                }
                if language.as_deref() != Some("sql") || setof || !outputs.is_empty() || variadic {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported SQL-standard function signature",
                    ));
                }
                return_body = true;
                break;
            } else if procedure && self.eat("begin") {
                self.expect("atomic")?;
                let start = self.tokens[self.cursor - 1].end;
                while !self.is("end") {
                    if self.eat("create") && self.is("table") {
                        return Err(SqlError::new(
                            "0A000",
                            "CREATE TABLE is not yet supported in unquoted SQL function body",
                        ));
                    }
                    if !self.is("insert") {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported SQL-standard procedure statement",
                        ));
                    }
                    self.statement()?;
                    self.expect(";")?;
                }
                let end = self.tokens[self.cursor].position - 1;
                self.expect("end")?;
                unique(
                    &mut body,
                    self.source[start..end].iter().collect::<String>(),
                )?;
                if language.is_none() {
                    language = Some("sql".into());
                }
                if language.as_deref() != Some("sql") {
                    return Err(SqlError::new(
                        "42P13",
                        "SQL function body requires language SQL",
                    ));
                }
                atomic_targets = Some(Vec::new());
                break;
            } else if self.eat("language") {
                unique(&mut language, self.identifier()?)?;
            } else if self.eat("as") {
                let Some(TokenKind::String(s)) = self.tokens.get(self.cursor).map(|t| &t.kind)
                else {
                    return Err(self.fail("expected function body string"));
                };
                unique(&mut body, s.clone())?;
                self.cursor += 1;
                if self.eat(",") {
                    let Some(TokenKind::String(s)) = self.tokens.get(self.cursor).map(|t| &t.kind)
                    else {
                        return Err(self.fail("expected link symbol string"));
                    };
                    symbol = Some(s.clone());
                    self.cursor += 1;
                }
            } else if self.eat("leakproof") {
                unique(&mut leakproof, true)?;
            } else if self.eat("return") {
                let start = self
                    .tokens
                    .get(self.cursor)
                    .ok_or_else(|| self.fail("expected RETURN expression"))?
                    .position
                    - 1;
                self.expr(0)?;
                let end = self
                    .tokens
                    .get(self.cursor)
                    .map_or(self.source.len(), |t| t.position - 1);
                let expression: String = self.source[start..end].iter().collect();
                unique(&mut body, format!("SELECT {expression}"))?;
                return_body = true;
                if language.is_none() {
                    language = Some("sql".to_string());
                }
                break;
            } else if procedure
                && (self.is("strict")
                    || self.is("window")
                    || self.is("volatile")
                    || self.is("stable")
                    || self.is("immutable")
                    || self.is("parallel")
                    || self.is("leakproof"))
            {
                return Err(
                    SqlError::new("42P13", "invalid attribute in procedure definition")
                        .at(self.tokens[self.cursor].position),
                );
            } else if self.eat("strict") {
                unique(&mut strict, true)?;
            } else if self.eat("immutable") {
                unique(&mut volatility, b'i')?;
            } else if self.eat("stable") {
                unique(&mut volatility, b's')?;
            } else if self.eat("volatile") {
                unique(&mut volatility, b'v')?;
            } else if self.eat("parallel") {
                unique(
                    &mut parallel,
                    match self.identifier()?.as_str() {
                        "safe" => b's',
                        "restricted" => b'r',
                        "unsafe" => b'u',
                        _ => return Err(self.fail("invalid parallel option")),
                    },
                )?;
            } else {
                return Err(SqlError::new("0A000", "function option is not supported"));
            }
        }
        if procedure
            && (!matches!(language.as_deref(), Some("plpgsql" | "sql"))
                || return_body
                || strict.is_some()
                || leakproof.is_some()
                || volatility.is_some()
                || parallel.is_some())
        {
            return Err(SqlError::new("0A000", "unsupported procedure options"));
        }
        if let Some(language) = language.as_deref() {
            if let Some(builtin) = body.as_ref().filter(|b| {
                language == "internal"
                    && !matches!(
                        b.as_str(),
                        "boolout"
                            | "textout"
                            | "lower"
                            | "varcharout"
                            | "varcharsend"
                            | "varcharrecv"
                            | "int4out"
                            | "int8out"
                            | "hashint4"
                            | "contsel"
                            | "contjoinsel"
                    )
                    && crate::sql::functions::named(b).is_none()
            }) {
                return Err(SqlError::new(
                    "42883",
                    format!("there is no built-in function named \"{builtin}\""),
                ));
            }
            if symbol.is_some() && language != "c" {
                return Err(SqlError::new(
                    "42P13",
                    format!("only one AS item needed for language \"{language}\""),
                ));
            }
        }
        let implicit = match implicit {
            Some((_, err)) if !matches!(language.as_deref(), Some("c" | "internal")) => {
                return Err(err);
            }
            other => other.map(|(ty, _)| ty),
        };
        let module = if language.as_deref() == Some("c") {
            let path = body
                .take()
                .ok_or_else(|| self.fail("no function body specified"))?;
            crate::sql::regress_module::load(&path)?;
            body = Some(symbol.unwrap_or_else(|| name.name.clone()));
            Some(path)
        } else {
            None
        };
        if setof
            && !table
            && !(language.as_deref() == Some("sql")
                && matches!(args.as_slice(), [(_, Type::Int4)])
                && result == Some(Type::Int4))
            && !(language.as_deref() == Some("plpgsql")
                && matches!(args.as_slice(), [(Some(_), Type::Text)])
                && result == Some(Type::Text))
            && !(language.as_deref() == Some("plpgsql") && args.is_empty() && !outputs.is_empty())
            && (!matches!(result, Some(Type::Composite(_)))
                || language.as_deref() != Some("sql")
                || args.len() > 1)
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported set-returning function signature",
            ));
        }
        if !literals.is_empty() && (language.as_deref() != Some("sql") || result.is_none()) {
            return Err(SqlError::new("0A000", "unsupported function defaults"));
        }
        let sql = match (language.as_deref(), result) {
            (Some("sql" | "c" | "plpgsql" | "internal"), Some(result)) => Some(Signature {
                atomic_targets,
                defaults,
                literals,
                procedure,
                variadic,
                output_name: None,
                outputs,
                setof,
                internal: language.as_deref() == Some("internal"),
                plpgsql: language.as_deref() == Some("plpgsql"),
                module,
                args,
                result,
                strict: strict.unwrap_or(false),
                return_body,
                leakproof: leakproof.unwrap_or(false),
                volatility: volatility.unwrap_or(b'v'),
                parallel: parallel.unwrap_or(b'u'),
            }),
            (Some("plpgsql"), None)
                if args.is_empty()
                    && leakproof.is_none()
                    && !return_body
                    && strict.is_none()
                    && parallel.is_none()
                    && volatility.is_none() =>
            {
                None
            }
            (None, _) => return Err(self.fail("no language specified")),
            _ => {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported function language or signature",
                ));
            }
        };
        let body = Body {
            event,
            source: body.ok_or_else(|| self.fail("no function body specified"))?,
            sql,
        };
        let native_io = body.sql.as_ref().is_some_and(|sig| {
            sig.module.is_some()
                && matches!(
                    (sig.types().as_slice(), sig.result),
                    ([Type::Cstring], Type::Base(_)) | ([Type::Base(_)], Type::Cstring)
                )
        });
        if native_io
            || implicit.is_some()
            || language.as_deref() == Some("internal")
                && !matches!(body.source.as_str(), "contsel" | "contjoinsel")
        {
            if replace {
                return Err(SqlError::new(
                    "0A000",
                    "cannot replace internal I/O functions",
                ));
            }
            return Ok(Statement::CastDdl(Box::new(
                crate::sql::base::Ddl::Internal(name, body, argpos, implicit),
            )));
        }
        Ok(Statement::CreateFunction(name, body, replace))
    }
}

// The single-assignment form has no observable intermediate state. Compile
// the local assignment to its declared cast and return that value once.
pub(in crate::sql) struct ScalarBody {
    pub execute_into: bool,
    pub discard: Option<Expr>,
    pub value: Expr,
    pub notice: Option<(String, Expr)>,
}

pub(in crate::sql) fn sql_procedure(
    source: &str,
    enums: &crate::sql::enums::Registry,
    arity: usize,
) -> Result<Vec<Statement>> {
    let mut parser = statement_parser(source, Some(enums), crate::sql::SearchPath::Public)?;
    for token in &parser.tokens {
        if let TokenKind::Parameter(index) = token.kind
            && (index == 0 || index > arity)
        {
            return Err(SqlError::new(
                "42P02",
                format!("there is no parameter ${index}"),
            ));
        }
    }
    let mut commands = Vec::new();
    while parser.cursor < parser.tokens.len() {
        if parser.eat(";") {
            continue;
        }
        if commands.len() >= crate::sql::plpgsql::MAX_STATEMENTS {
            return Err(SqlError::new("54000", "too many procedure statements"));
        }
        if !parser.is("call") && !parser.is("select") && !parser.is("insert") {
            return Err(SqlError::new(
                "0A000",
                "unsupported SQL procedure statement",
            ));
        }
        let statement = parser.statement()?;
        match &statement {
            Statement::Insert(_, _, _, returning, None, queries)
                if returning.is_empty() && queries.is_empty() => {}
            Statement::Call(..) => {}
            Statement::Select(q)
                if q.sources.is_empty()
                    && q.filter.is_none()
                    && q.group_by.is_empty()
                    && q.having.is_none()
                    && q.order.is_empty()
                    && q.unions.is_empty()
                    && q.memberships.is_empty()
                    && q.limit.is_none()
                    && q.offset.is_none()
                    && !q.distinct
                    && q.items.iter().all(|i| matches!(i, Item::Expr(..))) => {}
            _ => {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported SQL procedure statement",
                ));
            }
        }
        commands.push(statement);
        if parser.cursor < parser.tokens.len() {
            parser.expect(";")?;
        }
    }
    Ok(commands)
}

pub(in crate::sql) fn empty_procedure(source: &str) -> Result<()> {
    let mut parser = statement_parser(source, None, crate::sql::SearchPath::Public)?;
    parser.expect("begin")?;
    if !parser.eat("end") {
        return Err(SqlError::new(
            "0A000",
            "only empty procedure blocks are supported",
        ));
    }
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected tokens after procedure block"));
    }
    Ok(())
}

pub(in crate::sql) fn scalar_body(
    source: &str,
    enums: Option<&crate::sql::enums::Registry>,
    args: &[(Option<String>, Type)],
) -> Result<ScalarBody> {
    let mut parser = statement_parser(source, enums, crate::sql::SearchPath::Public)?;
    let unsupported = || SqlError::new("0A000", "unsupported scalar PL/pgSQL body");
    let local = if parser.eat("declare") {
        let name = parser.identifier()?;
        if args.iter().any(|(arg, _)| arg.as_ref() == Some(&name)) {
            return Err(unsupported());
        }
        let ty = parser.datatype()?;
        parser.expect(";")?;
        Some((name, ty))
    } else {
        None
    };
    parser.expect("begin")?;
    let notice = if parser.eat("raise") {
        parser.expect("notice")?;
        let message = parser.string_literal()?;
        if message.matches('%').count() != 1 {
            return Err(unsupported());
        }
        parser.expect(",")?;
        let arg = parser.expr(0)?;
        parser.expect(";")?;
        Some((message, arg))
    } else {
        None
    };
    let discard = if local.is_none() && notice.is_none() && parser.eat("execute") {
        let command = parser.string_literal()?;
        parser.expect(";")?;
        Some(discard_select(
            &command,
            crate::sql::SearchPath::Public,
            true,
        )?)
    } else {
        None
    };
    if discard.is_none() && parser.eat("execute") {
        let Some((name, Type::Text)) = local else {
            return Err(unsupported());
        };
        if notice.is_some() {
            return Err(unsupported());
        }
        let value = parser.expr(0)?;
        parser.expect("into")?;
        if parser.identifier()? != name {
            return Err(unsupported());
        }
        parser.expect(";")?;
        parser.expect("return")?;
        if parser.identifier()? != name {
            return Err(unsupported());
        }
        for token in [
            ";",
            "exception",
            "when",
            "others",
            "then",
            "return",
            "sqlerrm",
            ";",
            "end",
        ] {
            parser.expect(token)?;
        }
        parser.eat(";");
        if parser.cursor != parser.tokens.len() {
            return Err(unsupported());
        }
        return Ok(ScalarBody {
            value,
            notice: None,
            execute_into: true,
            discard: None,
        });
    }
    let result = if let Some((name, ty)) = local {
        if parser.identifier()? != name {
            return Err(unsupported());
        }
        parser.eat(":");
        parser.expect("=")?;
        let expr = parser.expr(0)?;
        parser.expect(";")?;
        parser.expect("return")?;
        if parser.identifier()? != name {
            return Err(unsupported());
        }
        Expr {
            position: expr.position,
            kind: ExprKind::Cast(Box::new(expr), ty, None, None),
        }
    } else if parser.eat("if") {
        // Every branch must exit the function. A searched CASE preserves
        // SQL NULL conditions and lazily evaluates just the selected return.
        let mut branches = Vec::new();
        loop {
            let condition = parser.expr(0)?;
            parser.expect("then")?;
            parser.expect("return")?;
            let value = parser.expr(0)?;
            parser.expect(";")?;
            branches.push((condition, value));
            if !parser.eat("elsif") {
                break;
            }
        }
        parser.expect("else")?;
        parser.expect("return")?;
        let fallback = parser.expr(0)?;
        parser.expect(";")?;
        parser.expect("end")?;
        parser.expect("if")?;
        Expr {
            position: branches[0].0.position,
            kind: ExprKind::Case(branches, Box::new(fallback), None),
        }
    } else {
        parser.expect("return")?;
        parser.expr(0)?
    };
    parser.expect(";")?;
    parser.expect("end")?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(unsupported());
    }
    Ok(ScalarBody {
        execute_into: false,
        discard,
        value: result,
        notice,
    })
}

pub(in crate::sql) fn integer_values(source: &str) -> Result<Vec<crate::sql::bind::Bound>> {
    use crate::sql::bind::{self, Kind};
    fn supported(expr: &crate::sql::bind::Bound) -> bool {
        match &expr.kind {
            Kind::Literal(Value::Integer(_) | Value::Null) | Kind::Parameter(0) => true,
            Kind::UnaryMinus(arg) | Kind::UnaryPlus(arg) => supported(arg),
            Kind::Binary(op, a, b) if matches!(op.as_str(), "+" | "-" | "*") => {
                supported(a) && supported(b)
            }
            _ => false,
        }
    }
    let mut p = statement_parser(source, None, crate::sql::SearchPath::Public)?;
    let mut rows = Vec::new();
    let select = p.eat("select");
    if !select {
        p.expect("values")?;
    }
    loop {
        if rows.len() >= 512 {
            return Err(SqlError::new(
                "54000",
                "SQL function VALUES row limit exceeded",
            ));
        }
        if !select {
            p.expect("(")?;
        }
        let mut args = vec![p.expr(0)?];
        if !select {
            p.expect(")")?;
        }
        crate::sql::parameters::resolve_rows(std::slice::from_mut(&mut args), &[Type::Int4])?;
        let bound = bind::bind(&args[0], &[])?;
        if bound.ty != Type::Int4 || !supported(&bound) {
            return Err(SqlError::new(
                "0A000",
                "SQL function VALUES requires integer expressions",
            ));
        }
        rows.push(bound);
        if select || !p.eat(",") {
            break;
        }
    }
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.syntax());
    }
    Ok(rows)
}

pub(in crate::sql) fn return_query(
    source: &str,
    enums: &crate::sql::enums::Registry,
) -> Result<Select> {
    fn relation(source: &Source) -> bool {
        match source {
            Source::Table(..) | Source::Only(..) => true,
            Source::Join(a, b, ..) | Source::Using(a, b, ..) => relation(a) && relation(b),
            _ => false,
        }
    }
    let mut p = statement_parser(source, Some(enums), crate::sql::SearchPath::Public)?;
    for word in ["begin", "return", "query", "select"] {
        p.expect(word)?;
    }
    let query = p.select()?;
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len()
        || !query.sources.iter().all(relation)
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
    {
        return Err(SqlError::new(
            "0A000",
            "RETURN QUERY requires one SELECT over tables",
        ));
    }
    Ok(query)
}

pub(in crate::sql) fn empty_block(source: &str) -> Result<bool> {
    let mut p = statement_parser(source, None, crate::sql::SearchPath::Public)?;
    if !p.eat("begin") || !p.eat("end") {
        return Ok(false);
    }
    p.eat(";");
    Ok(p.cursor == p.tokens.len())
}

pub(in crate::sql) fn perform_handler(
    source: &str,
    enums: Option<&crate::sql::enums::Registry>,
) -> Result<(Expr, String, String, String)> {
    let mut p = statement_parser(source, enums, crate::sql::SearchPath::Public)?;
    p.expect("begin")?;
    p.expect("perform")?;
    let expr = p.expr(0)?;
    p.expect(";")?;
    p.expect("raise")?;
    p.expect("exception")?;
    let message = p.string_literal()?;
    p.expect(";")?;
    p.expect("exception")?;
    p.expect("when")?;
    let code = match p.identifier()?.as_str() {
        "invalid_parameter_value" => "22023",
        "division_by_zero" => "22012",
        "numeric_value_out_of_range" => "22003",
        "invalid_text_representation" => "22P02",
        _ => return Err(SqlError::new("0A000", "unsupported exception condition")),
    };
    p.expect("then")?;
    p.expect("raise")?;
    p.expect("notice")?;
    let notice = p.string_literal()?;
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() || message.contains('%') || notice.contains('%') {
        return Err(SqlError::new("0A000", "unsupported exception handler"));
    }
    Ok((expr, message, code.into(), notice))
}

/// Parse a source-free scalar SELECT, never a command or a statement batch.
pub(in crate::sql) fn dynamic_select(source: &str, path: crate::sql::SearchPath) -> Result<Expr> {
    discard_select(source, path, false)
}

fn discard_select(source: &str, path: crate::sql::SearchPath, discard: bool) -> Result<Expr> {
    let unsupported = || SqlError::new("0A000", "EXECUTE requires one supported scalar SELECT");
    if source.len() > 16384 {
        return Err(SqlError::new("54000", "dynamic expression limit exceeded"));
    }
    let mut p = statement_parser(source, None, path)?;
    if !p.eat("select") {
        return Err(unsupported());
    }
    if p.tokens.len() > 256 {
        return Err(SqlError::new("54000", "dynamic expression limit exceeded"));
    }
    let expr = p.expr(0)?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    // Check the whole tree before binding. Disallow subqueries, user routines,
    // parameters, catalog access, and calls that can modify session state.
    fn allowed(e: &Expr, depth: usize) -> bool {
        if depth > 24 {
            return false;
        }
        match &e.kind {
            ExprKind::Literal(..) => true,
            ExprKind::Cast(
                inner,
                Type::Date
                | Type::Timestamp(_)
                | Type::Timestamptz(_)
                | Type::Text
                | Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Numeric
                | Type::Float8
                | Type::Bool
                | Type::Scalar(crate::sql::discovery::Kind::Interval)
                | Type::IntervalModified(_),
                ..,
            ) => allowed(inner, depth + 1),
            ExprKind::UnaryMinus(inner) | ExprKind::UnaryPlus(inner) => allowed(inner, depth + 1),
            ExprKind::Binary(op, a, b)
                if matches!(
                    op.as_str(),
                    "+" | "-" | "*" | "/" | "%" | "||" | "=" | "<>" | "<" | ">"
                ) =>
            {
                allowed(a, depth + 1) && allowed(b, depth + 1)
            }
            _ => false,
        }
    }
    // A discarded transaction ID still assigns the caller's transaction.
    // Only permit the direct zero-argument built-in behind this guard.
    if discard
        && matches!(&expr.kind, ExprKind::Call(name, args)
        if args.is_empty() && matches!(crate::sql::txid::Function::named(name),
            Some(crate::sql::txid::Function::Current | crate::sql::txid::Function::Assigned)))
    {
        return Ok(expr);
    }
    if !allowed(&expr, 0) {
        return Err(unsupported());
    }
    Ok(expr)
}

pub(in crate::sql) fn return_from(body: &str) -> Result<Option<Select>> {
    let mut p = statement_parser(body, None, crate::sql::SearchPath::Public)?;
    if !p.eat("begin")
        || !p.eat("return")
        || !p
            .tokens
            .iter()
            .any(|t| matches!(&t.kind,TokenKind::Word(w) if w=="from"))
    {
        return Ok(None);
    }
    let query = p.nested_select()?;
    if query.sources.is_empty() {
        return Ok(None);
    }
    if !matches!(query.items.as_slice(), [Item::Expr(_, _)]) {
        return Err(SqlError::new(
            "0A000",
            "scalar RETURN requires one expression",
        ));
    }
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.fail("trailing function body clauses"));
    }
    Ok(Some(query))
}

pub(in crate::sql) fn insert_block(
    source: &str,
    enums: Option<&crate::sql::enums::Registry>,
    path: crate::sql::SearchPath,
) -> Result<Option<Vec<Statement>>> {
    let mut p = statement_parser(source, enums, path)?;
    if !p.eat("begin") || !p.is("insert") {
        return Ok(None);
    }
    let mut commands = Vec::new();
    while p.is("insert") {
        if commands.len() >= crate::sql::plpgsql::MAX_STATEMENTS {
            return Err(SqlError::new("54000", "too many block statements"));
        }
        let command = p.statement()?;
        if !matches!(&command, Statement::Insert(_, _, _, returning, _, queries) if returning.is_empty() && queries.is_empty())
        {
            return Err(SqlError::new(
                "0A000",
                "expected INSERT VALUES without RETURNING",
            ));
        }
        p.expect(";")?;
        commands.push(command);
    }
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.fail("trailing function body clauses"));
    }
    Ok(Some(commands))
}

pub(in crate::sql) enum DdlAction {
    DropIndex { conditional: bool },
    Perform,
    AlterColumnType,
    DropDomain { cascade: bool },
}

pub(in crate::sql) struct DdlBlock {
    pub target: RelationName,
    pub action: DdlAction,
    pub result: bool,
    statement: String,
    context: String,
}

impl DdlBlock {
    pub(in crate::sql) fn statement(&self) -> Result<Statement> {
        match self.action {
            DdlAction::DropDomain { cascade } => {
                Ok(Administration::DropDomain(self.target.clone(), cascade).statement())
            }
            DdlAction::AlterColumnType => parse(&self.statement),
            DdlAction::DropIndex { conditional } => {
                let stmt = Statement::DropIndex(vec![self.target.clone()], false);
                Ok(if conditional {
                    Statement::ConditionalDrop(Box::new(stmt), "DROP INDEX")
                } else {
                    stmt
                })
            }
            DdlAction::Perform => Err(SqlError::new("0A000", "PERFORM requires resolution")),
        }
    }

    pub(in crate::sql) fn with_context(&self, mut error: SqlError) -> SqlError {
        error.position = None;
        error.context = Some(match error.context {
            Some(inner) => format!("{inner}\n{}", self.context).into(),
            None => self.context.clone().into(),
        });
        error
    }
}

// Retain the statement exactly as written for PL/pgSQL error context. DDL
// resolves the relation at execution time, as it can be created later.
pub(in crate::sql) fn ddl_block(
    definition: &crate::sql::routines::Definition,
) -> Result<Option<DdlBlock>> {
    let mut p = statement_parser(&definition.body, None, crate::sql::SearchPath::Public)?;
    if !p.eat("begin") || !(p.is("alter") || p.is("drop")) {
        return Ok(None);
    }
    let start = p.tokens[p.cursor].position - 1;
    let line = 1 + p.source[..start].iter().filter(|&&c| c == '\n').count();
    let (target, action) = if p.eat("drop") {
        p.expect("domain")?;
        let name = p.relation_name()?;
        let cascade = p.eat("cascade");
        if !cascade {
            p.eat("restrict");
        }
        (name, DdlAction::DropDomain { cascade })
    } else {
        p.expect("alter")?;
        p.expect("table")?;
        let name = p.relation_name()?;
        p.expect("alter")?;
        p.eat("column");
        p.identifier()?;
        p.expect("type")?;
        p.datatype()?;
        if p.eat("using") {
            p.expr(0)?;
        }
        (name, DdlAction::AlterColumnType)
    };
    let statement: String = p.source[start..p.tokens[p.cursor - 1].end].iter().collect();
    p.expect(";")?;
    p.expect("return")?;
    let result = p.eat("true");
    if !result {
        p.expect("false")?;
    }
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.syntax());
    }
    let name = crate::sql::regclass::quote(&definition.name);
    let qualified = if definition.schema == "public" {
        name
    } else {
        format!("{}.{name}", crate::sql::regclass::quote(&definition.schema))
    };
    let types = definition
        .types()
        .iter()
        .map(|ty| ty.display_name())
        .collect::<Vec<_>>()
        .join(",");
    let context = format!(
        "SQL statement \"{statement}\"\nPL/pgSQL function {qualified}({types}) line {line} at SQL statement"
    );
    Ok(Some(DdlBlock {
        target,
        action,
        result,
        statement,
        context,
    }))
}

pub(in crate::sql) fn index_ddl(
    def: &crate::sql::routines::Definition,
) -> Result<Option<DdlBlock>> {
    let Some(sig) = &def.sql else { return Ok(None) };
    if !sig.plpgsql
        || sig.procedure
        || sig.setof
        || sig.variadic
        || !sig.outputs.is_empty()
        || sig.strict
    {
        return Ok(None);
    }
    let drop = sig.result == Type::Void && sig.args.is_empty() && sig.volatility == b'v';
    let wrapper = sig.result == Type::Int4 && sig.types() == [Type::Int4] && sig.volatility == b'i';
    if !drop && !wrapper {
        return Ok(None);
    }
    let mut p = statement_parser(&def.body, None, crate::sql::SearchPath::Public)?;
    if !p.eat("begin") || !(drop && p.is("drop") || wrapper && p.is("perform")) {
        return Ok(None);
    }
    let start = p.tokens[p.cursor].position - 1;
    let line = 1 + p.source[..start].iter().filter(|&&c| c == '\n').count();
    let (action, target, label, types, statement) = if drop {
        p.expect("drop")?;
        if !p.eat("index") {
            return Ok(None);
        }
        let conditional = p.eat("if");
        if conditional {
            p.expect("exists")?
        }
        let name = p.relation_name()?;
        let sql = p.source[start..p.tokens[p.cursor - 1].end]
            .iter()
            .collect::<String>();
        (
            DdlAction::DropIndex { conditional },
            name,
            "SQL statement",
            "",
            sql,
        )
    } else {
        p.expect("perform")?;
        let start = p.tokens.get(p.cursor).ok_or_else(|| p.syntax())?.position - 1;
        let name = p.relation_name()?;
        p.expect("(")?;
        p.expect(")")?;
        let call = p.source[start..p.tokens[p.cursor - 1].end]
            .iter()
            .collect::<String>();
        p.expect(";")?;
        p.expect("return")?;
        if !matches!(p.expr(0)?.kind, ExprKind::Parameter(1, _)) {
            return Err(SqlError::new(
                "0A000",
                "PERFORM wrapper must return its input",
            ));
        }
        (
            DdlAction::Perform,
            name,
            "PERFORM",
            "integer",
            format!("SELECT {call}"),
        )
    };
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.syntax());
    }
    let mut name = crate::sql::regclass::quote(&def.name);
    if def.schema != "public" {
        name = format!("{}.{}", crate::sql::regclass::quote(&def.schema), name)
    }
    let context = format!(
        "SQL statement \"{statement}\"\nPL/pgSQL function {name}({types}) line {line} at {label}"
    );
    Ok(Some(DdlBlock {
        target,
        action,
        result: false,
        statement,
        context,
    }))
}

impl DdlBlock {
    pub(in crate::sql) fn resolve_index(
        self,
        registry: &crate::sql::routines::Registry,
        path: crate::sql::SearchPath,
    ) -> Result<Self> {
        if !matches!(self.action, DdlAction::Perform) {
            return Ok(self);
        }
        let target = &self.target;
        let missing = || {
            self.with_context(SqlError::new(
                "42883",
                format!("function {target}() does not exist"),
            ))
        };
        if target.schema.is_none() && !path.public_visible(None) {
            return Err(missing());
        }
        let id = registry
            .resolve_signature(
                target.schema.as_deref().unwrap_or("public"),
                &target.name,
                &[],
            )
            .ok_or_else(missing)?;
        let mut inner = index_ddl(&registry.definitions[&id])?
            .filter(|block| matches!(block.action, DdlAction::DropIndex { .. }))
            .ok_or_else(|| SqlError::new("0A000", "PERFORM requires a DROP INDEX function"))?;
        inner.context.push('\n');
        inner.context.push_str(&self.context);
        Ok(inner)
    }
}

pub(in crate::sql) struct Dynamic {
    pub prefix: String,
    pub scans: [Option<bool>; 2],
    pub result: Type,
}

pub(in crate::sql) fn dynamic(source: &str, sig: &Signature) -> Result<Dynamic> {
    let unsupported = || SqlError::new("0A000", "unsupported dynamic query function");
    let [(Some(arg), Type::Text)] = sig.args.as_slice() else {
        return Err(unsupported());
    };
    if !sig.setof
        || !sig.plpgsql
        || !matches!(sig.result, Type::Text | Type::Json)
        || (sig.outputs.is_empty() && sig.result != Type::Text)
        || sig.outputs.iter().any(|o| o.name == *arg)
        || sig.strict
        || sig.volatility != b'v'
        || sig.parallel != b'u'
    {
        return Err(unsupported());
    }
    let mut p = statement_parser(source, None, crate::sql::SearchPath::Public)?;
    p.expect("begin")?;
    let mut scans = [None; 2];
    while p.eat("set") {
        let setting = match p.identifier()?.as_str() {
            "enable_seqscan" => 0,
            "enable_bitmapscan" => 1,
            _ => return Err(unsupported()),
        };
        p.expect("=")?;
        scans[setting] = Some(if p.eat("on") {
            true
        } else {
            p.expect("off")?;
            false
        });
        p.expect(";")?;
    }
    for token in ["return", "query", "execute"] {
        p.expect(token)?;
    }
    let mut prefix = String::new();
    if matches!(
        p.tokens.get(p.cursor).map(|t| &t.kind),
        Some(TokenKind::String(_))
    ) {
        prefix = p.string_literal()?;
        p.expect("||")?;
    }
    if &p.identifier()? != arg {
        return Err(unsupported());
    }
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(Dynamic {
        prefix,
        scans,
        result: sig.result,
    })
}
