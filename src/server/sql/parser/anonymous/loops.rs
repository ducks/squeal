use super::{MAX_STATEMENTS, string};
use crate::sql::{Catalog, engine, parser::*};

const MAX_ITERATIONS: i64 = 2048;
const MAX_STEPS: usize = 4096;

pub(in crate::sql) struct Program {
    variable: String,
    first: i32,
    last: i32,
    actions: Vec<Action>,
}

enum Action {
    Write(Box<Statement>),
    Raise(SqlError),
    Notice(Vec<String>),
    Exists(Box<Select>, bool, Vec<Action>),
    Protected(Vec<Action>, &'static str, Vec<Action>),
}

pub(super) fn condition(name: &str) -> Result<&'static str> {
    Ok(match name {
        "reading_sql_data_not_permitted" => "2F004",
        "data_corrupted" => "XX001",
        "raise_exception" => "P0001",
        "unique_violation" => "23505",
        "not_null_violation" => "23502",
        "check_violation" => "23514",
        "foreign_key_violation" => "23503",
        "undefined_file" => "58P01",
        "undefined_object" => "42704",
        "division_by_zero" => "22012",
        "numeric_value_out_of_range" => "22003",
        _ => return Err(SqlError::new("0A000", "unsupported exception condition")),
    })
}

pub(super) fn compile(parser: &mut Parser<'_>) -> Result<Program> {
    parser.expect("begin")?;
    parser.expect("for")?;
    let variable = parser.identifier()?;
    parser.expect("in")?;
    let number = |p: &mut Parser<'_>| {
        i32::try_from(p.sequence_integer()?)
            .map_err(|_| SqlError::new("22003", "integer out of range"))
    };
    let first = number(parser)?;
    parser.expect("..")?;
    let last = number(parser)?;
    if i64::from(last) - i64::from(first) >= MAX_ITERATIONS {
        return Err(SqlError::new(
            "54000",
            "anonymous loop iteration limit exceeded",
        ));
    }
    parser.expect("loop")?;
    let mut budget = MAX_STATEMENTS;
    let actions = actions(parser, &variable, 0, false, &mut budget)?;
    parser.expect("end")?;
    parser.expect("loop")?;
    parser.expect(";")?;
    parser.expect("end")?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected syntax after anonymous block"));
    }
    Ok(Program {
        variable,
        first,
        last,
        actions,
    })
}

fn actions(
    parser: &mut Parser<'_>,
    variable: &str,
    depth: usize,
    protected: bool,
    budget: &mut usize,
) -> Result<Vec<Action>> {
    if depth > 8 {
        return Err(SqlError::new(
            "54000",
            "anonymous control nesting limit exceeded",
        ));
    }
    let mut result = Vec::new();
    while !parser.is("end") && !parser.is("exception") {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| SqlError::new("54000", "too many block statements"))?;
        if parser.eat("null") {
            parser.expect(";")?;
            continue;
        }
        let action = if parser.is("insert") || parser.is("delete") {
            let statement = parser.statement()?;
            let returning = match &statement {
                Statement::Insert(_, _, _, r, None, queries) if queries.is_empty() => !r.is_empty(),
                Statement::InsertSelect(_, _, _, r, None) => !r.is_empty(),
                Statement::Mutation(_, None, _, scope, queries)
                    if queries.is_empty() && scope.current.is_none() =>
                {
                    !scope.returning.is_empty()
                }
                _ => return Err(SqlError::new("0A000", "unsupported anonymous write")),
            };
            if returning {
                return Err(SqlError::new(
                    "42601",
                    "query has no destination for result data",
                ));
            }
            Action::Write(Box::new(statement))
        } else if parser.eat("raise") {
            if parser.eat("notice") {
                let format = string(parser)?;
                let mut fragments = vec![String::new()];
                let mut chars = format.chars().peekable();
                while let Some(c) = chars.next() {
                    if c != '%' || chars.next_if_eq(&'%').is_some() {
                        fragments.last_mut().unwrap().push(c);
                    } else {
                        parser.expect(",")?;
                        if parser.identifier()? != variable {
                            return Err(SqlError::new(
                                "0A000",
                                "expected the integer loop variable",
                            ));
                        }
                        fragments.push(String::new());
                    }
                }
                Action::Notice(fragments)
            } else {
                let (code, message) = if parser.eat("exception") {
                    ("P0001", string(parser)?)
                } else {
                    let code = condition(&parser.identifier()?)?;
                    parser.expect("using")?;
                    parser.expect("message")?;
                    parser.expect("=")?;
                    (code, string(parser)?)
                };
                Action::Raise(SqlError::new(code, message))
            }
        } else if parser.eat("if") {
            let negate = parser.eat("not");
            parser.expect("exists")?;
            parser.expect("(")?;
            parser.expect("select")?;
            let mut query = parser.nested_select()?;
            parser.expect(")")?;
            if !query.unions.is_empty()
                || !query.group_by.is_empty()
                || query.having.is_some()
                || query.limit.is_some()
                || query.offset.is_some()
                || !matches!(
                    query.items.as_slice(),
                    [Item::Star(_)]
                        | [Item::Expr(
                            Expr {
                                kind: ExprKind::Literal(..),
                                ..
                            },
                            _
                        )]
                )
            {
                return Err(SqlError::new("0A000", "unsupported anonymous EXISTS query"));
            }
            query.items = vec![Item::Expr(
                Expr {
                    position: 1,
                    kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
                },
                None,
            )];
            query.limit = Some(Expr {
                position: 1,
                kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
            });
            parser.expect("then")?;
            let body = actions(parser, variable, depth + 1, protected, budget)?;
            parser.expect("end")?;
            parser.expect("if")?;
            Action::Exists(Box::new(query), negate, body)
        } else if !protected && parser.eat("begin") {
            let body = actions(parser, variable, depth + 1, true, budget)?;
            parser.expect("exception")?;
            parser.expect("when")?;
            let code = condition(&parser.identifier()?)?;
            parser.expect("then")?;
            let handler = actions(parser, variable, depth + 1, true, budget)?;
            parser.expect("end")?;
            Action::Protected(body, code, handler)
        } else {
            return Err(SqlError::new(
                "0A000",
                "unsupported anonymous loop statement",
            ));
        };
        result.push(action);
        parser.expect(";")?;
    }
    Ok(result)
}

// VALUES has no input relation. Bind the loop variable only where it
// cannot shadow an input column, leaving qualified SQL references intact.
fn substitute(expr: &mut Expr, name: &str, n: i32) {
    match &mut expr.kind {
        ExprKind::Column(None, column) if column == name => {
            expr.kind = ExprKind::Literal(Value::Integer(n.into()), Type::Int4)
        }
        ExprKind::Binary(_, a, b) => {
            substitute(a, name, n);
            substitute(b, name, n);
        }
        ExprKind::UnaryMinus(arg) | ExprKind::UnaryPlus(arg) | ExprKind::Cast(arg, ..) => {
            substitute(arg, name, n)
        }
        ExprKind::Call(_, args) => {
            for arg in args {
                substitute(arg, name, n);
            }
        }
        _ => {}
    }
}

impl Program {
    pub(in crate::sql) fn run(
        &self,
        catalog: &mut Catalog,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
        check: impl Fn(&mut Statement) -> Result<()>,
    ) -> Result<bool> {
        let mut dirty = false;
        let mut executor = Executor {
            context,
            check: &check,
            variable: &self.variable,
            iteration: self.first,
            steps: MAX_STEPS,
            notices,
            notice_bytes: 0,
        };
        for n in self.first..=self.last {
            context.check_timeout()?;
            executor.iteration = n;
            dirty |= executor.execute(catalog, &self.actions)?;
        }
        Ok(dirty)
    }
}

struct Executor<'a> {
    context: EvaluationContext<'a>,
    check: &'a dyn Fn(&mut Statement) -> Result<()>,
    variable: &'a str,
    iteration: i32,
    steps: usize,
    notices: &'a mut Vec<SqlError>,
    notice_bytes: usize,
}

impl Executor<'_> {
    fn execute(&mut self, catalog: &mut Catalog, actions: &[Action]) -> Result<bool> {
        let mut dirty = false;
        for action in actions {
            self.context.check_timeout()?;
            self.steps = self
                .steps
                .checked_sub(1)
                .ok_or_else(|| SqlError::new("54000", "anonymous execution step limit exceeded"))?;
            match action {
                Action::Notice(parts) => {
                    let message = parts.join(&self.iteration.to_string());
                    self.notice_bytes += message.len();
                    if self.notice_bytes > 8 * 1024 * 1024 {
                        return Err(SqlError::new(
                            "54000",
                            "anonymous block memory limit exceeded",
                        ));
                    }
                    self.notices.push(SqlError::new("00000", message));
                }
                Action::Raise(error) => return Err(error.clone()),
                Action::Write(statement) => {
                    let mut statement = (**statement).clone();
                    if let Statement::Insert(_, _, rows, ..) = &mut statement {
                        for expr in rows.iter_mut().flatten() {
                            substitute(expr, self.variable, self.iteration);
                        }
                    } else if let Statement::Mutation(_, None, Some(filter), ..) = &mut statement {
                        substitute(filter, self.variable, self.iteration);
                    }
                    (self.check)(&mut statement)?;
                    engine::execute_with_context(statement, catalog, self.context)?;
                    dirty = true;
                }
                Action::Exists(query, negate, body) => {
                    let mut statement = Statement::Select((**query).clone());
                    (self.check)(&mut statement)?;
                    let found = !engine::execute_with_context(statement, catalog, self.context)?
                        .rows
                        .is_empty();
                    if found != *negate {
                        dirty |= self.execute(catalog, body)?;
                    }
                }
                Action::Protected(body, code, handler) => {
                    // Only publish a successful subtransaction. The handler
                    // observes the exact pre-block rows and index state.
                    let mut child = catalog.clone();
                    match self.execute(&mut child, body) {
                        Ok(true) => {
                            *catalog = child;
                            dirty = true;
                        }
                        Ok(false) => {}
                        Err(error) if error.code == *code => {
                            dirty |= self.execute(catalog, handler)?
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        Ok(dirty)
    }
}
