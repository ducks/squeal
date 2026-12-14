use super::relation::RelationName;
use super::types::*;

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub position: usize,
}
#[derive(Clone, Debug)]
pub enum ExprKind {
    CurrentTimestamp(Option<u8>),
    Default,
    InferredParameter(usize, std::sync::Arc<super::inference::Context>),
    Parameter(usize, Option<Type>),
    Literal(Value, Type),
    Column(Option<String>, String),
    Cast(Box<Expr>, Type, Option<usize>, Option<String>),
    UnaryPlus(Box<Expr>),
    UnaryMinus(Box<Expr>),
    Not(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Is(Box<Expr>, Option<bool>, bool, bool),
    Call(String, Vec<Expr>),
    Coalesce(Vec<Expr>),
    NullIf(Vec<Expr>),
    MinMax(bool, Vec<Expr>),
    Case(Vec<(Expr, Expr)>, Box<Expr>),
    In(Box<Expr>, Vec<Expr>, bool),
}
#[derive(Clone, Debug)]
pub enum Item {
    Star(Option<String>),
    Expr(Expr, Option<String>),
}
#[derive(Clone, Debug)]
pub enum JoinType {
    Inner,
    Left,
}
#[derive(Clone, Debug)]
pub enum Source {
    Table(RelationName, Option<String>),
    Function(String, Vec<Expr>),
    Join(Box<Source>, Box<Source>, Expr, JoinType),
}
#[derive(Clone, Debug)]
pub struct Select {
    pub distinct: bool,
    pub items: Vec<Item>,
    pub sources: Vec<Source>,
    pub filter: Option<Expr>,
    pub order: Vec<(Expr, bool)>,
    pub limit: Option<Expr>,
    pub offset: Option<Expr>,
}
#[derive(Clone, Debug)]
pub enum Statement {
    Setting(super::settings::SettingsCommand),
    Begin,
    Commit,
    Rollback,
    Empty,
    Select(Select),
    Create(RelationName, Vec<ColumnDefinition>, Vec<(String, String)>),
    AlterDefault(RelationName, String, Option<Expr>),
    AlterSequenceOwner(RelationName, Option<(RelationName, String)>),
    CreateSequence(RelationName, super::sequence::Options),
    Insert(RelationName, Option<Vec<String>>, Vec<Vec<Expr>>),
    Drop(RelationName),
    DropSequence(RelationName),
    CopyFrom(RelationName, Option<Vec<String>>),
}

// The outer option marks NOT NULL; its inner option holds an explicit name.
pub type ColumnDefinition = (String, Type, Option<Option<String>>, Option<Expr>);
#[derive(Clone, Debug)]
enum TokenKind {
    Parameter(usize),
    Word(String),
    Quoted(String),
    String(String),
    Number(String),
    Decimal(String),
    Symbol(String),
}
#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    position: usize,
}

fn tokenize(sql: &str) -> Result<Vec<Token>> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        if chars[i..].starts_with(&['-', '-']) {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if chars[i..].starts_with(&['/', '*']) {
            let mut depth = 1;
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i..].starts_with(&['/', '*']) {
                    depth += 1;
                    i += 2;
                } else if chars[i..].starts_with(&['*', '/']) {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth != 0 {
                return Err(SqlError::new("42601", "unterminated comment"));
            }
            continue;
        }
        let position = i + 1;
        let kind = if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            i += 1;
            let mut value = String::new();
            loop {
                if i == chars.len() {
                    return Err(SqlError::new("42601", "unterminated quoted value").at(position));
                }
                if chars[i] == quote {
                    i += 1;
                    if i < chars.len() && chars[i] == quote {
                        value.push(quote);
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    value.push(chars[i]);
                    i += 1;
                }
            }
            if quote == '\'' {
                TokenKind::String(value)
            } else {
                TokenKind::Quoted(value)
            }
        } else if chars[i] == '$' && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                return Err(SqlError::new("42601", "trailing junk after parameter").at(position));
            }
            let number: String = chars[start..i].iter().collect();
            let index = number
                .parse::<i32>()
                .map_err(|_| SqlError::new("42601", "parameter number too large").at(position))?
                as usize;
            if index > super::parameters::MAX_PARAMETERS {
                return Err(SqlError::new("54000", "parameter index limit exceeded").at(position));
            }
            TokenKind::Parameter(index)
        } else if chars[i].is_ascii_digit()
            || chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)
        {
            let start = i;
            while chars.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
            let mut decimal = false;
            if chars.get(i) == Some(&'.') && chars.get(i + 1) != Some(&'.') {
                decimal = true;
                i += 1;
                while chars.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
            }
            if matches!(chars.get(i), Some('e' | 'E')) {
                decimal = true;
                i += 1;
                if matches!(chars.get(i), Some('+' | '-')) {
                    i += 1;
                }
                let exponent = i;
                while chars.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
                if exponent == i {
                    return Err(SqlError::new("42601", "invalid numeric exponent").at(position));
                }
            }
            if chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                return Err(
                    SqlError::new("42601", "trailing junk after numeric literal").at(position),
                );
            }
            let value = chars[start..i].iter().collect();
            if decimal {
                TokenKind::Decimal(value)
            } else {
                TokenKind::Number(value)
            }
        } else if chars[i].is_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || ['_', '$'].contains(&chars[i]))
            {
                i += 1;
            }
            TokenKind::Word(chars[start..i].iter().collect::<String>().to_lowercase())
        } else {
            let mut symbol = chars[i].to_string();
            i += 1;
            if i < chars.len()
                && ["::", "<=", ">=", "<>", "!="]
                    .contains(&format!("{symbol}{}", chars[i]).as_str())
            {
                symbol.push(chars[i]);
                i += 1;
            }
            TokenKind::Symbol(symbol)
        };
        tokens.push(Token { kind, position });
        if tokens.len() > 10000 {
            return Err(SqlError::new("54000", "too many SQL tokens"));
        }
    }
    Ok(tokens)
}

struct Parser {
    source: Vec<char>,
    tokens: Vec<Token>,
    cursor: usize,
    depth: usize,
}
impl Parser {
    fn is(&self, value: &str) -> bool {
        self.tokens.get(self.cursor).is_some_and(|t| match &t.kind {
            TokenKind::Word(s) | TokenKind::Symbol(s) => s == value,
            _ => false,
        })
    }
    fn eat(&mut self, value: &str) -> bool {
        if self.is(value) {
            self.cursor += 1;
            true
        } else {
            false
        }
    }
    fn fail(&self, message: &str) -> SqlError {
        SqlError::new("42601", message).at(self.tokens.get(self.cursor).map_or(1, |t| t.position))
    }
    fn expect(&mut self, value: &str) -> Result<()> {
        if self.eat(value) {
            Ok(())
        } else {
            Err(self.fail(&format!("expected {value}")))
        }
    }
    fn identifier(&mut self) -> Result<String> {
        match self.tokens.get(self.cursor).map(|t| &t.kind) {
            Some(TokenKind::Word(value) | TokenKind::Quoted(value)) => {
                let value = value.clone();
                self.cursor += 1;
                Ok(value)
            }
            _ => Err(self.fail("expected identifier")),
        }
    }
    fn datatype(&mut self) -> Result<Type> {
        let scalar = self.scalar_datatype()?;
        if !self.is("[") {
            return Ok(scalar);
        }
        let element = super::array::Element::from_type(scalar).ok_or_else(|| {
            SqlError::new(
                "0A000",
                format!("arrays of {} are not supported", scalar.display_name()),
            )
        })?;
        while self.eat("[") {
            if matches!(
                self.tokens.get(self.cursor).map(|token| &token.kind),
                Some(TokenKind::Number(_))
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "array type dimension declarations are not supported",
                ));
            }
            self.expect("]")?;
        }
        Ok(Type::Array(element))
    }
    fn cast_datatype(&mut self) -> Result<(Type, String)> {
        let start = self.cursor;
        let ty = self.datatype()?;
        let internal_name = matches!(self.tokens.get(start).map(|token| &token.kind),
            Some(TokenKind::Word(name) | TokenKind::Quoted(name)) if name.starts_with('_'));
        let label = match ty {
            Type::Array(element) if !internal_name => element.ty().name(),
            _ => ty.name(),
        };
        Ok((ty, label.into()))
    }
    fn scalar_datatype(&mut self) -> Result<Type> {
        let type_position = self
            .tokens
            .get(self.cursor)
            .map_or(1, |token| token.position);
        if matches!(self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::Quoted(name)) if name == "char")
        {
            self.cursor += 1;
            return Ok(Type::Char);
        }
        let name = self.identifier()?;
        let name = if name == "double" {
            self.expect("precision")?;
            "float8".to_owned()
        } else if name == "character" || name == "char" {
            if !self.eat("varying") {
                return Err(SqlError::new(
                    "0A000",
                    "SQL CHAR is not supported; internal byte type requires quoted \"char\"",
                ));
            }
            "varchar".to_owned()
        } else {
            name
        };
        let ty = Type::named(&name)?;
        if ty == Type::Numeric && self.eat("(") {
            let mut modifiers = Vec::new();
            loop {
                let negative = self.eat("-");
                if !negative {
                    self.eat("+");
                }
                let token = self
                    .tokens
                    .get(self.cursor)
                    .cloned()
                    .ok_or_else(|| self.fail("expected numeric type modifier"))?;
                let TokenKind::Number(value) = token.kind else {
                    return Err(self.fail("expected numeric type modifier"));
                };
                self.cursor += 1;
                let signed = format!("{}{value}", if negative { "-" } else { "" });
                modifiers.push(
                    signed
                        .parse::<i32>()
                        .map_err(|_| self.fail("numeric type modifier must be a signed integer"))?,
                );
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
            let (precision, scale) = match modifiers.as_slice() {
                [precision] => (*precision, 0),
                [precision, scale] => (*precision, *scale),
                _ => return Err(SqlError::new("22023", "invalid NUMERIC type modifier")),
            };
            return super::numeric::modifier(precision, scale);
        }
        if matches!(ty, Type::Timestamp(_) | Type::Timestamptz(_)) {
            let precision = if self.eat("(") {
                let token = self
                    .tokens
                    .get(self.cursor)
                    .cloned()
                    .ok_or_else(|| self.fail("expected precision"))?;
                let TokenKind::Number(value) = token.kind else {
                    return Err(self.fail("expected precision"));
                };
                self.cursor += 1;
                self.expect(")")?;
                let precision: u8 = value.parse().map_err(|_| {
                    SqlError::new("0A000", "timestamp precision outside 0..6 is not supported")
                })?;
                if precision > 6 {
                    return Err(SqlError::new(
                        "0A000",
                        "timestamp precision outside 0..6 is not supported",
                    ));
                }
                Some(precision)
            } else {
                None
            };
            let mut with_timezone = matches!(ty, Type::Timestamptz(_));
            if self.eat("without") {
                self.expect("time")?;
                self.expect("zone")?;
                if with_timezone {
                    return Err(self.fail("timestamptz cannot specify WITHOUT TIME ZONE"));
                }
            } else if self.eat("with") {
                self.expect("time")?;
                self.expect("zone")?;
                with_timezone = true;
            }
            return Ok(if with_timezone {
                Type::Timestamptz(precision)
            } else {
                Type::Timestamp(precision)
            });
        }
        if matches!(ty, Type::Varchar(_)) && self.eat("(") {
            if self.is("-") {
                return Err(SqlError::new("42601", "syntax error at or near \"-\"")
                    .at(self.tokens[self.cursor].position));
            }
            let token = self
                .tokens
                .get(self.cursor)
                .cloned()
                .ok_or_else(|| self.fail("expected type modifier"))?;
            let TokenKind::Number(value) = token.kind else {
                return Err(self.fail("expected type modifier"));
            };
            self.cursor += 1;
            self.expect(")")?;
            let length: u32 = value.parse().map_err(|_| {
                SqlError::new("22023", "invalid character varying length").at(token.position)
            })?;
            if length == 0 {
                return Err(
                    SqlError::new("22023", "length for type varchar must be at least 1")
                        .at(type_position),
                );
            }
            if length > super::varchar::MAX_LENGTH {
                return Err(SqlError::new(
                    "22023",
                    format!(
                        "length for type varchar cannot exceed {}",
                        super::varchar::MAX_LENGTH
                    ),
                )
                .at(type_position));
            }
            return Ok(Type::Varchar(Some(length)));
        }
        Ok(ty)
    }
    fn expr(&mut self, minimum: u8) -> Result<Expr> {
        self.depth += 1;
        if self.depth > 64 {
            return Err(SqlError::new("54000", "expression nesting limit exceeded"));
        }
        let token = self
            .tokens
            .get(self.cursor)
            .cloned()
            .ok_or_else(|| self.fail("expected expression"))?;
        self.cursor += 1;
        let position = token.position;
        let kind = match token.kind {
            TokenKind::Quoted(s) => {
                if self.eat("(") {
                    ExprKind::Call(s, self.arguments()?)
                } else if self.eat(".") {
                    self.qualified_expression(s)?
                } else {
                    ExprKind::Column(None, s)
                }
            }
            TokenKind::String(s) => ExprKind::Literal(Value::Text(s), Type::Unknown),
            TokenKind::Number(s) => Self::integer(&s)?,
            TokenKind::Decimal(s) => {
                ExprKind::Literal(Value::Numeric(super::numeric::input(&s)?), Type::Numeric)
            }
            TokenKind::Parameter(index) => ExprKind::Parameter(index, None),
            TokenKind::Symbol(s) if s == "-" || s == "+" => {
                // Bare negative constants must include the int8 minimum. A
                // following cast belongs to the operand instead of the sign.
                if s == "-"
                    && matches!(
                        self.tokens.get(self.cursor).map(|t| &t.kind),
                        Some(TokenKind::Number(_))
                    )
                    && !matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind), Some(TokenKind::Symbol(op)) if op == "::")
                {
                    let TokenKind::Number(number) = &self.tokens[self.cursor].kind else {
                        unreachable!()
                    };
                    let literal = Self::integer(&format!("-{number}"))?;
                    self.cursor += 1;
                    literal
                } else {
                    let inner = self.expr(6)?;
                    if s == "+" {
                        ExprKind::UnaryPlus(Box::new(inner))
                    } else if let ExprKind::Literal(Value::Integer(number), _) = inner.kind {
                        Self::integer(&(-(number as i128)).to_string())?
                    } else {
                        ExprKind::UnaryMinus(Box::new(inner))
                    }
                }
            }
            TokenKind::Symbol(s) if s == "(" => {
                let e = self.expr(0)?;
                self.expect(")")?;
                e.kind
            }
            TokenKind::Word(s) if s == "not" => ExprKind::Not(Box::new(self.expr(3)?)),
            TokenKind::Word(s) if s == "true" || s == "false" => {
                ExprKind::Literal(Value::Bool(s == "true"), Type::Bool)
            }
            TokenKind::Word(s) if s == "null" => ExprKind::Literal(Value::Null, Type::Unknown),
            TokenKind::Word(s) if s == "default" => ExprKind::Default,
            TokenKind::Word(s) if s == "current_timestamp" => {
                let precision = if self.eat("(") {
                    let Some(Token {
                        kind: TokenKind::Number(number),
                        ..
                    }) = self.tokens.get(self.cursor)
                    else {
                        return Err(self.fail("expected integer timestamp precision"));
                    };
                    let precision =
                        number
                            .parse::<u8>()
                            .ok()
                            .filter(|n| *n <= 6)
                            .ok_or_else(|| {
                                SqlError::new(
                                    "0A000",
                                    "CURRENT_TIMESTAMP precision supports 0 through 6",
                                )
                                .at(position)
                            })?;
                    self.cursor += 1;
                    self.expect(")")?;
                    Some(precision)
                } else {
                    None
                };
                ExprKind::CurrentTimestamp(precision)
            }
            TokenKind::Word(s) if s == "case" => {
                if !self.is("when") {
                    return Err(SqlError::new("0A000", "simple CASE is not supported").at(position));
                }
                let mut branches = Vec::new();
                while self.eat("when") {
                    let condition = self.expr(0)?;
                    self.expect("then")?;
                    let result = self.expr(0)?;
                    branches.push((condition, result));
                }
                let fallback = if self.eat("else") {
                    self.expr(0)?
                } else {
                    Expr {
                        kind: ExprKind::Literal(Value::Null, Type::Unknown),
                        position,
                    }
                };
                self.expect("end")?;
                ExprKind::Case(branches, Box::new(fallback))
            }
            TokenKind::Word(s) if s == "coalesce" && self.is("(") => {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                ExprKind::Coalesce(self.arguments()?)
            }
            TokenKind::Word(s)
                if ["nullif", "greatest", "least"].contains(&s.as_str()) && self.is("(") =>
            {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                let args = self.arguments()?;
                if s == "nullif" {
                    if args.len() != 2 {
                        return Err(self.fail("NULLIF requires two arguments"));
                    }
                    ExprKind::NullIf(args)
                } else {
                    ExprKind::MinMax(s == "greatest", args)
                }
            }
            TokenKind::Word(s)
                if (s == "double" && self.is("precision"))
                    || ((s == "character" || s == "char") && self.is("varying"))
                    || (s == "varchar" && self.is("("))
                    || ((s == "timestamp" || s == "timestamptz")
                        && (self.is("(") || self.is("without") || self.is("with"))) =>
            {
                self.cursor -= 1;
                let (ty, label) = self.cast_datatype()?;
                if !matches!(
                    self.tokens.get(self.cursor).map(|token| &token.kind),
                    Some(TokenKind::String(_))
                ) {
                    return Err(self.fail("expected string literal after type declaration"));
                }
                let value = self.expr(7)?;
                ExprKind::Cast(Box::new(value), ty, None, Some(label))
            }
            TokenKind::Word(s) => {
                if self.eat("(") {
                    ExprKind::Call(s, self.arguments()?)
                } else if matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                ) && s != "char"
                    && Type::named(&s).is_ok()
                {
                    let value = self.expr(7)?;
                    ExprKind::Cast(Box::new(value), Type::named(&s)?, None, None)
                } else if self.eat(".") {
                    self.qualified_expression(s)?
                } else {
                    ExprKind::Column(None, s)
                }
            }
            _ => return Err(self.fail("unsupported expression")),
        };
        let mut left = Expr { kind, position };
        let mut in_seen = false;
        loop {
            let not_in = self.is("not")
                && matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                    Some(TokenKind::Word(word)) if word == "in");
            if (self.is("in") || not_in) && minimum <= 5 {
                if in_seen {
                    return Err(self.fail("chained IN requires parentheses"));
                }
                in_seen = true;
                let operator_position = self.tokens[self.cursor].position;
                self.cursor += if not_in { 2 } else { 1 };
                self.expect("(")?;
                if self.is("select") {
                    return Err(SqlError::new("0A000", "IN subqueries are not supported"));
                }
                let mut args = Vec::new();
                loop {
                    if args.len() == 128 {
                        return Err(SqlError::new("54000", "IN list limit exceeded"));
                    }
                    args.push(self.expr(0)?);
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                left = Expr {
                    position: operator_position,
                    kind: ExprKind::In(Box::new(left), args, not_in),
                };
                continue;
            }
            if self.is("::") && minimum <= 6 {
                let cast_position = self.tokens[self.cursor].position;
                self.cursor += 1;
                let (ty, label) = self.cast_datatype()?;
                left = Expr {
                    position,
                    kind: ExprKind::Cast(Box::new(left), ty, Some(cast_position), Some(label)),
                };
                continue;
            }
            if self.is("is") && minimum <= 3 {
                self.cursor += 1;
                let negate = self.eat("not");
                let null_test = self.is("null");
                let target = if self.eat("true") {
                    Some(true)
                } else if self.eat("false") {
                    Some(false)
                } else if self.eat("unknown") || self.eat("null") {
                    None
                } else {
                    return Err(self.fail("expected boolean test"));
                };
                left = Expr {
                    position,
                    kind: ExprKind::Is(Box::new(left), target, negate, null_test),
                };
                continue;
            }
            let operator = ["or", "and", "=", "<>", "!=", "<", ">", "<=", ">="]
                .iter()
                .find(|op| self.is(op))
                .copied();
            let Some(operator) = operator else {
                break;
            };
            let precedence = match operator {
                "or" => 1,
                "and" => 2,
                _ => 4,
            };
            if precedence < minimum {
                break;
            }
            self.cursor += 1;
            let right = self.expr(precedence + 1)?;
            left = Expr {
                position,
                kind: ExprKind::Binary(operator.into(), Box::new(left), Box::new(right)),
            };
        }
        self.depth -= 1;
        Ok(left)
    }
    fn qualified_expression(&mut self, schema: String) -> Result<ExprKind> {
        let name = self.identifier()?;
        if self.eat("(") {
            if schema != "pg_catalog" {
                return Err(SqlError::new(
                    "0A000",
                    "function schemas other than pg_catalog are not supported",
                ));
            }
            Ok(ExprKind::Call(name, self.arguments()?))
        } else {
            Ok(ExprKind::Column(Some(schema), name))
        }
    }

    fn integer(s: &str) -> Result<ExprKind> {
        let value = s.parse::<i64>().map_err(|_| {
            SqlError::new(
                "22003",
                "integer literal is outside the supported int8 range",
            )
        })?;
        Ok(ExprKind::Literal(
            Value::Integer(value),
            if i32::try_from(value).is_ok() {
                Type::Int4
            } else {
                Type::Int8
            },
        ))
    }
    fn arguments(&mut self) -> Result<Vec<Expr>> {
        let mut values = Vec::new();
        if self.eat(")") {
            return Ok(values);
        }
        loop {
            values.push(self.expr(0)?);
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        Ok(values)
    }
    fn source_atom(&mut self) -> Result<Source> {
        let name = self.relation_name()?;
        if self.eat("(") {
            if name.schema.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "qualified function names are not supported",
                ));
            }
            Ok(Source::Function(name.name, self.arguments()?))
        } else {
            let alias = if self.eat("as") {
                Some(self.identifier()?)
            } else {
                None
            };
            Ok(Source::Table(name, alias))
        }
    }

    fn joined_source(&mut self) -> Result<Source> {
        let mut source = self.source_atom()?;
        let mut depth = 0;
        while self.is("join") || self.is("inner") || self.is("left") {
            depth += 1;
            if depth > 64 {
                return Err(SqlError::new("54000", "join nesting limit exceeded"));
            }
            let join_type = if self.eat("left") {
                self.eat("outer");
                JoinType::Left
            } else {
                self.eat("inner");
                JoinType::Inner
            };
            self.expect("join")?;
            let right = self.source_atom()?;
            self.expect("on")?;
            source = Source::Join(Box::new(source), Box::new(right), self.expr(0)?, join_type);
        }
        Ok(source)
    }

    fn select(&mut self) -> Result<Select> {
        let distinct = self.eat("distinct");
        if distinct {
            if self.eat("on") {
                return Err(SqlError::new("0A000", "DISTINCT ON is not supported"));
            }
        } else {
            self.eat("all");
        }
        let mut items = Vec::new();
        loop {
            if self.eat("*") {
                items.push(Item::Star(None));
            } else if self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|t| matches!(&t.kind, TokenKind::Symbol(s) if s == "."))
                && self
                    .tokens
                    .get(self.cursor + 2)
                    .is_some_and(|t| matches!(&t.kind, TokenKind::Symbol(s) if s == "*"))
            {
                let name = self.identifier()?;
                self.cursor += 2;
                items.push(Item::Star(Some(name)));
            } else {
                let expr = self.expr(0)?;
                let alias = if self.eat("as") {
                    Some(self.identifier()?)
                } else {
                    None
                };
                items.push(Item::Expr(expr, alias));
            }
            if !self.eat(",") {
                break;
            }
        }
        let mut sources = Vec::new();
        if self.eat("from") {
            loop {
                sources.push(self.joined_source()?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        let filter = if self.eat("where") {
            Some(self.expr(0)?)
        } else {
            None
        };
        let mut order = Vec::new();
        if self.eat("order") {
            self.expect("by")?;
            loop {
                let expr = self.expr(0)?;
                let desc = self.eat("desc");
                if !desc {
                    self.eat("asc");
                }
                order.push((expr, desc));
                if !self.eat(",") {
                    break;
                }
            }
        }
        let mut limit = None;
        let mut offset = None;
        let mut seen_limit = false;
        let mut seen_offset = false;
        loop {
            if !seen_limit && self.eat("limit") {
                seen_limit = true;
                if !self.eat("all") {
                    limit = Some(self.expr(0)?);
                }
            } else if !seen_offset && self.eat("offset") {
                seen_offset = true;
                offset = Some(self.expr(0)?);
            } else {
                break;
            }
        }
        Ok(Select {
            distinct,
            items,
            sources,
            filter,
            order,
            limit,
            offset,
        })
    }
    fn statement(&mut self) -> Result<Statement> {
        if self.eat("alter") {
            if self.eat("sequence") {
                let name = self.relation_name()?;
                self.expect("owned")?;
                self.expect("by")?;
                let owner = if self.eat("none") {
                    None
                } else {
                    let first = self.identifier()?;
                    self.expect(".")?;
                    let second = self.identifier()?;
                    if self.eat(".") {
                        Some((RelationName::new(Some(first), second), self.identifier()?))
                    } else {
                        Some((RelationName::new(None, first), second))
                    }
                };
                return Ok(Statement::AlterSequenceOwner(name, owner));
            }
            self.expect("table")?;
            self.eat("only");
            let name = self.relation_name()?;
            self.expect("alter")?;
            self.eat("column");
            let column = self.identifier()?;
            let default = if self.eat("set") {
                self.expect("default")?;
                Some(self.expr(0)?)
            } else {
                self.expect("drop")?;
                self.expect("default")?;
                None
            };
            return Ok(Statement::AlterDefault(name, column, default));
        }
        if self.eat("set") {
            let local = if self.eat("local") {
                true
            } else {
                self.eat("session");
                false
            };
            let time_zone = self.eat("time");
            let name = if time_zone {
                self.expect("zone")?;
                "timezone".to_owned()
            } else {
                self.identifier()?
            };
            if !time_zone && !self.eat("to") {
                self.expect("=")?;
            }
            let value = if self.eat("default") {
                None
            } else {
                let quote_identifiers = name.eq_ignore_ascii_case("search_path");
                let mut values = vec![self.setting_value(quote_identifiers)?];
                while self.eat(",") {
                    values.push(self.setting_value(quote_identifiers)?);
                }
                Some(values.join(", "))
            };
            return Ok(Statement::Setting(super::settings::SettingsCommand::Set {
                local,
                name,
                value,
            }));
        }
        if self.eat("show") {
            let name = self.identifier()?;
            return Ok(Statement::Setting(super::settings::SettingsCommand::Show {
                name,
            }));
        }
        if self.eat("reset") {
            let name = if self.eat("all") {
                None
            } else {
                Some(self.identifier()?)
            };
            return Ok(Statement::Setting(
                super::settings::SettingsCommand::Reset { name },
            ));
        }
        if self.eat("start") {
            self.expect("transaction")?;
            return Ok(Statement::Begin);
        }
        let control = if self.eat("begin") {
            Some(Statement::Begin)
        } else if self.eat("commit") || self.eat("end") {
            Some(Statement::Commit)
        } else if self.eat("rollback") || self.eat("abort") {
            Some(Statement::Rollback)
        } else {
            None
        };
        if let Some(control) = control {
            if !self.eat("work") {
                self.eat("transaction");
            }
            return Ok(control);
        }
        if self.cursor == self.tokens.len() {
            return Ok(Statement::Empty);
        }
        if self.eat("select") {
            return Ok(Statement::Select(self.select()?));
        }
        if self.eat("create") {
            if self.eat("sequence") {
                if self.is("if") {
                    return Err(SqlError::new(
                        "0A000",
                        "CREATE SEQUENCE IF NOT EXISTS is not supported",
                    ));
                }
                let name = self.relation_name()?;
                return Ok(Statement::CreateSequence(name, self.sequence_options()?));
            }
            if ["temp", "temporary", "unlogged"]
                .iter()
                .any(|word| self.is(word))
            {
                return Err(SqlError::new(
                    "0A000",
                    "temporary and unlogged relations are not supported",
                ));
            }
            self.expect("table")?;
            let name = self.relation_name()?;
            self.expect("(")?;
            let mut columns = Vec::new();
            let mut checks = Vec::new();
            loop {
                if self.eat("constraint") {
                    let check_name = self.identifier()?;
                    if !self.eat("check") {
                        return Err(SqlError::new(
                            "0A000",
                            "only named table CHECK constraints are supported",
                        ));
                    }
                    self.expect("(")?;
                    let start = self
                        .tokens
                        .get(self.cursor)
                        .ok_or_else(|| self.fail("expected check expression"))?
                        .position
                        - 1;
                    self.expr(0)?;
                    let end = self
                        .tokens
                        .get(self.cursor)
                        .ok_or_else(|| self.fail("expected closing check parenthesis"))?
                        .position
                        - 1;
                    self.expect(")")?;
                    checks.push((check_name, self.source[start..end].iter().collect()));
                    if checks.len() > 32 {
                        return Err(SqlError::new(
                            "54000",
                            "CHECK constraint count limit exceeded",
                        ));
                    }
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") {
                        return Err(SqlError::new(
                            "0A000",
                            "CHECK constraint options are not supported",
                        ));
                    }
                    continue;
                }
                if self.is("check") {
                    return Err(SqlError::new(
                        "0A000",
                        "unnamed CHECK constraints are not supported",
                    ));
                }
                let column = self.identifier()?;
                let ty = self.datatype()?;
                let mut nullability = None;
                let mut constraint_name: Option<String> = None;
                let mut default = None;
                loop {
                    let explicit = if self.eat("constraint") {
                        if let Some(Token {
                            kind: TokenKind::Word(word),
                            ..
                        }) = self.tokens.get(self.cursor)
                        {
                            if super::keywords::COL_ID_FORBIDDEN.contains(&word.as_str()) {
                                return Err(
                                    self.fail(&format!("syntax error at or near \"{word}\""))
                                );
                            }
                        }
                        let value = self.identifier()?;
                        if value.is_empty() || value.len() > 63 || value.contains('\0') {
                            return Err(SqlError::new(
                                "0A000",
                                "constraint names must contain 1 to 63 bytes and no zero byte",
                            ));
                        }
                        if !self.is("not") {
                            return Err(SqlError::new(
                                "0A000",
                                "only named NOT NULL column constraints are supported",
                            ));
                        }
                        Some(value)
                    } else {
                        None
                    };
                    if self.eat("default") {
                        if default.is_some() {
                            return Err(SqlError::new(
                                "42601",
                                format!(
                                    "multiple default values specified for column \"{column}\" of table \"{}\"",
                                    name.name
                                ),
                            ));
                        }
                        default = Some(self.expr(0).map_err(|error| {
                            if ["+", "-", "*", "/", "."].iter().any(|token| self.is(token)) {
                                SqlError::new("0A000", "column default expression is not supported")
                            } else {
                                error
                            }
                        })?);
                        if !self.is(",")
                            && !self.is(")")
                            && !self.is("not")
                            && !self.is("null")
                            && !self.is("default")
                            && !self.is("constraint")
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "column default expression is not supported",
                            ));
                        }
                        continue;
                    }
                    let not_null = if self.eat("not") {
                        self.expect("null")?;
                        true
                    } else if self.eat("null") {
                        false
                    } else {
                        break;
                    };
                    if nullability.is_some_and(|previous| previous != not_null) {
                        return Err(SqlError::new(
                            "42601",
                            format!(
                                "conflicting NULL/NOT NULL declarations for column \"{column}\" of table \"{}\"",
                                name.name
                            ),
                        ));
                    }
                    nullability = Some(not_null);
                    if let Some(value) = explicit {
                        if let Some(previous) = &constraint_name {
                            if previous != &value {
                                return Err(SqlError::new(
                                    "XX000",
                                    format!(
                                        "conflicting not-null constraint names \"{previous}\" and \"{value}\""
                                    ),
                                ));
                            }
                        }
                        constraint_name = Some(value);
                    }
                    if self.is("no") || self.is("deferrable") || self.is("initially")
                        || (self.is("not") && !self.tokens.get(self.cursor + 1).is_some_and(|token| matches!(&token.kind, TokenKind::Word(word) if word == "null")))
                    {
                        return Err(SqlError::new("0A000", "NOT NULL constraint options are not supported"));
                    }
                }
                if self.is("check") {
                    return Err(SqlError::new(
                        "0A000",
                        "inline CHECK constraints are not supported",
                    ));
                }
                columns.push((
                    column,
                    ty,
                    nullability.unwrap_or(false).then_some(constraint_name),
                    default,
                ));
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
            return Ok(Statement::Create(name, columns, checks));
        }
        if self.eat("copy") {
            let name = self.relation_name()?;
            let columns = if self.eat("(") {
                let mut columns = vec![self.identifier()?];
                while self.eat(",") {
                    columns.push(self.identifier()?);
                }
                self.expect(")")?;
                Some(columns)
            } else {
                None
            };
            self.expect("from")?;
            if !self.eat("stdin") {
                return Err(SqlError::new("0A000", "only COPY FROM STDIN is supported"));
            }
            return Ok(Statement::CopyFrom(name, columns));
        }
        if self.eat("insert") {
            self.expect("into")?;
            let name = self.relation_name()?;
            let columns = if self.eat("(") {
                let mut cols = Vec::new();
                loop {
                    cols.push(self.identifier()?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
                Some(cols)
            } else {
                None
            };
            if self.is("default") {
                if columns.is_some() {
                    return Err(self.fail("syntax error at or near \"DEFAULT\""));
                }
                self.cursor += 1;
                self.expect("values")?;
                return Ok(Statement::Insert(name, columns, vec![vec![]]));
            }
            self.expect("values")?;
            let mut rows = Vec::new();
            loop {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                let mut row = Vec::new();
                loop {
                    row.push(self.expr(0)?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
                rows.push(row);
                if !self.eat(",") {
                    break;
                }
            }
            return Ok(Statement::Insert(name, columns, rows));
        }
        if self.eat("drop") {
            if self.eat("sequence") {
                if self.is("if") {
                    return Err(SqlError::new(
                        "0A000",
                        "DROP SEQUENCE IF EXISTS is not supported",
                    ));
                }
                return Ok(Statement::DropSequence(self.relation_name()?));
            }
            self.expect("table")?;
            return Ok(Statement::Drop(self.relation_name()?));
        }
        Err(SqlError::new("0A000", "statement is not supported"))
    }

    fn sequence_integer(&mut self) -> Result<i64> {
        let negative = self.eat("-");
        if !negative {
            self.eat("+");
        }
        let Some(Token {
            kind: TokenKind::Number(value),
            ..
        }) = self.tokens.get(self.cursor)
        else {
            return Err(self.fail("expected integer sequence option"));
        };
        let value = if negative {
            format!("-{value}")
        } else {
            value.clone()
        };
        self.cursor += 1;
        super::integer::input(&value, Type::Int8)
    }

    fn sequence_options(&mut self) -> Result<super::sequence::Options> {
        let mut options = super::sequence::Options::default();
        let mut seen = std::collections::BTreeSet::new();
        while self.cursor < self.tokens.len() && !self.is(";") {
            let position = self.tokens[self.cursor].position;
            let no = self.eat("no");
            let Some(Token {
                kind: TokenKind::Word(option),
                ..
            }) = self.tokens.get(self.cursor)
            else {
                return Err(self.fail("expected sequence option"));
            };
            let option = option.clone();
            self.cursor += 1;
            if ![
                "as",
                "increment",
                "minvalue",
                "maxvalue",
                "start",
                "cache",
                "cycle",
            ]
            .contains(&option.as_str())
                || (no && !["minvalue", "maxvalue", "cycle"].contains(&option.as_str()))
            {
                return Err(SqlError::new("0A000", "sequence option is not supported").at(position));
            }
            if !seen.insert(option.clone()) {
                return Err(SqlError::new("42601", "conflicting or redundant options").at(position));
            }
            match option.as_str() {
                "as" => options.ty = Some(self.datatype()?),
                "increment" => {
                    self.eat("by");
                    options.increment = Some(self.sequence_integer()?);
                }
                "start" => {
                    self.eat("with");
                    options.start = Some(self.sequence_integer()?);
                }
                "minvalue" => {
                    options.min = Some(if no {
                        None
                    } else {
                        Some(self.sequence_integer()?)
                    })
                }
                "maxvalue" => {
                    options.max = Some(if no {
                        None
                    } else {
                        Some(self.sequence_integer()?)
                    })
                }
                "cache" => options.cache = Some(self.sequence_integer()?),
                "cycle" => options.cycle = Some(!no),
                _ => unreachable!(),
            }
        }
        Ok(options)
    }

    fn relation_name(&mut self) -> Result<RelationName> {
        let first = self.identifier()?;
        let name = if self.eat(".") {
            RelationName::new(Some(first), self.identifier()?)
        } else {
            RelationName::new(None, first)
        };
        if self.is(".") {
            return Err(SqlError::new(
                "0A000",
                "database-qualified relation names are not supported",
            ));
        }
        Ok(name)
    }

    fn setting_value(&mut self, quote_identifiers: bool) -> Result<String> {
        let sign = if self.eat("-") {
            Some('-')
        } else if self.eat("+") {
            Some('+')
        } else {
            None
        };
        if let Some(sign) = sign {
            let Some(Token {
                kind: TokenKind::Number(value),
                ..
            }) = self.tokens.get(self.cursor)
            else {
                return Err(self.fail("expected a numeric configuration value"));
            };
            let value = format!("{sign}{value}");
            self.cursor += 1;
            return Ok(value);
        }
        let value = match self.tokens.get(self.cursor).map(|token| &token.kind) {
            Some(TokenKind::Word(value) | TokenKind::String(value) | TokenKind::Number(value)) => {
                value.clone()
            }
            Some(TokenKind::Quoted(value)) if quote_identifiers => {
                format!("\"{}\"", value.replace('"', "\"\""))
            }
            Some(TokenKind::Quoted(value)) => value.clone(),
            _ => return Err(self.fail("expected a configuration value")),
        };
        self.cursor += 1;
        Ok(value)
    }
}

pub fn parse_type_name(name: &str) -> Result<Type> {
    let mut parser = Parser {
        source: name.chars().collect(),
        tokens: tokenize(name)?,
        cursor: 0,
        depth: 0,
    };
    let ty = parser.datatype()?;
    if parser.cursor != parser.tokens.len() {
        return Err(SqlError::new("42601", "invalid type name"));
    }
    Ok(ty)
}

pub fn parse_relation_name(name: &str) -> Result<RelationName> {
    // Relation-name input follows SplitIdentifierString, not the SQL lexer:
    // comment markers are identifier text here, never executable SQL trivia.
    let invalid = || SqlError::new("42602", "invalid name syntax");
    let numeric = name.trim().trim_start_matches(['+', '-']);
    if name == "-" || (!numeric.is_empty() && numeric.bytes().all(|b| b.is_ascii_digit())) {
        return Err(SqlError::new(
            "0A000",
            "numeric regclass identifiers are not supported",
        ));
    }
    let space = |c: char| matches!(c, ' ' | '\t'..='\r');
    let mut input = name.chars().peekable();
    let mut parts = Vec::new();
    loop {
        while input.peek().is_some_and(|c| space(*c)) {
            input.next();
        }
        if input.peek().is_none() {
            return Err(invalid());
        }
        let mut part = String::new();
        if input.peek() == Some(&'"') {
            input.next();
            loop {
                match input.next() {
                    Some('"') if input.peek() == Some(&'"') => {
                        input.next();
                        part.push('"');
                    }
                    Some('"') => break,
                    Some(c) => part.push(c),
                    None => return Err(invalid()),
                }
            }
        } else {
            while input.peek().is_some_and(|c| *c != '.' && !space(*c)) {
                part.push(input.next().unwrap().to_ascii_lowercase());
            }
            if part.is_empty() {
                return Err(invalid());
            }
        }
        if part.contains('\0') {
            return Err(invalid());
        }
        if part.len() > 63 {
            return Err(SqlError::new(
                "0A000",
                "sequence name components longer than 63 bytes are not supported",
            ));
        }
        parts.push(part);
        while input.peek().is_some_and(|c| space(*c)) {
            input.next();
        }
        match input.next() {
            None => break,
            Some('.') if parts.len() < 2 => {}
            Some('.') => {
                return Err(SqlError::new(
                    "0A000",
                    "database-qualified sequence names are not supported",
                ));
            }
            _ => return Err(invalid()),
        }
    }
    let relation = parts.pop().ok_or_else(invalid)?;
    Ok(RelationName::new(parts.pop(), relation))
}

pub fn parse(sql: &str) -> Result<Statement> {
    let mut parser = Parser {
        source: sql.chars().collect(),
        tokens: tokenize(sql)?,
        cursor: 0,
        depth: 0,
    };
    let result = parser.statement()?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(SqlError::new(
            "0A000",
            "trailing clauses or multiple statements are not supported",
        )
        .at(parser.tokens[parser.cursor].position));
    }
    Ok(result)
}

pub(super) fn check_expression(sql: &str) -> Result<Expr> {
    let mut parser = Parser {
        source: sql.chars().collect(),
        tokens: tokenize(sql)?,
        cursor: 0,
        depth: 0,
    };
    let expr = parser.expr(0)?;
    if parser.cursor != parser.tokens.len() {
        return Err(SqlError::new(
            "0A000",
            "unsupported CHECK expression syntax",
        ));
    }
    Ok(expr)
}
