// Precedence climbing for SQL/JSON paths. Keep the precedence and kind of
// each printed fragment until we know how its parent will use it.
use super::*;
use std::sync::LazyLock;

const ATOM: u8 = 8;
const UNARY: u8 = 6;

struct Expr {
    text: String,
    precedence: u8,
    predicate: bool,
    number: bool,
}
impl Expr {
    fn atom(text: String) -> Self {
        Self {
            text,
            precedence: ATOM,
            predicate: false,
            number: false,
        }
    }
    fn wrap(mut self, threshold: u8) -> String {
        if self.precedence <= threshold {
            self.text.insert(0, '(');
            self.text.push(')');
        }
        self.text
    }
}

fn limit() -> SqlError {
    SqlError::new("54000", "JSONPath expression limit exceeded")
}

pub(super) fn parse(text: &str) -> Result<String> {
    let mut p = Parser {
        text,
        filters: 0,
        subscripts: 0,
        steps: 0,
    };
    let expr = p.expression(0, 0)?;
    if !p.rest().is_empty() {
        return Err(p.error());
    }
    Ok(expr.wrap(UNARY))
}

struct Parser<'a> {
    text: &'a str,
    filters: usize,
    subscripts: usize,
    steps: usize,
}

impl<'a> Parser<'a> {
    fn rest(&mut self) -> &'a str {
        self.text = self.text.trim_start_matches(space);
        self.text
    }
    fn take(&mut self, token: &str) -> bool {
        self.rest();
        eat(&mut self.text, token)
    }
    fn word(&mut self, word: &str) -> bool {
        let rest = self.rest();
        if rest
            .get(..word.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(word))
            && rest[word.len()..].chars().next().is_none_or(special)
        {
            self.text = &rest[word.len()..];
            true
        } else {
            false
        }
    }
    fn error(&mut self) -> SqlError {
        let c = self.rest().chars().next().filter(|c| special(*c));
        syntax(
            "syntax error",
            &c.map_or_else(String::new, |c| c.to_string()),
        )
    }
    fn expect(&mut self, token: &str) -> Result<()> {
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error())
        }
    }
    fn quoted(&mut self) -> Result<String> {
        if !self.rest().starts_with('"') {
            return Err(self.error());
        }
        let mut out = String::new();
        string(&mut self.text, &mut out)?;
        Ok(out)
    }
    fn tick(&mut self) -> Result<()> {
        self.steps += 1;
        if self.steps > 4096 {
            return Err(limit());
        }
        Ok(())
    }
    fn number(&mut self, integer_only: bool) -> Result<String> {
        static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
                r"(?x)^(?:0[xX][a-fA-F0-9](?:_?[a-fA-F0-9])*
                    |0[bB][01](?:_?[01])*
                    |0[oO][0-7](?:_?[0-7])*
                    |(?:(?:0|[1-9](?:_?[0-9])*)(?:\.(?:[0-9](?:_?[0-9])*)?)?|\.[0-9](?:_?[0-9])*)(?:[eE][+-]?[0-9](?:_?[0-9])*)?)"
            ).unwrap()
        });
        let input = self.rest();
        let Some(m) = TOKEN.find(input) else {
            return Err(self.error());
        };
        let token = m.as_str();
        self.text = &input[token.len()..];
        if let Some(c) = self.text.chars().next().filter(|c| !special(*c)) {
            // The scanner chooses the longest matching token. A bare
            // identifier can outmatch the decimal + one junk byte rule.
            let plain = input
                .chars()
                .take_while(|ch| !special(*ch))
                .map(char::len_utf8)
                .sum::<usize>();
            let end = token.len() + c.len_utf8();
            if plain > end
                || matches!(
                    token.as_bytes(),
                    [b'0', b'b' | b'B' | b'x' | b'X' | b'o' | b'O', ..]
                )
            {
                return Err(syntax("syntax error", ""));
            }
            return Err(syntax("trailing junk after numeric literal", &input[..end]));
        }
        if integer_only
            && !token.starts_with("0x")
            && !token.starts_with("0X")
            && token.contains(['.', 'e', 'E'])
        {
            return Err(syntax("syntax error", token));
        }
        Ok(crate::sql::numeric::input(token)?.output())
    }
    fn expression(&mut self, min: u8, depth: usize) -> Result<Expr> {
        if depth > 48 {
            return Err(limit());
        }
        self.tick()?;
        let mut left = self.primary(depth)?;
        loop {
            self.rest();
            if left.text.len() > 1024 * 1024 {
                return Err(limit());
            }
            if min <= 3 && self.word("is") {
                if !left.predicate || !self.word("unknown") {
                    return Err(self.error());
                }
                left.text = format!("({}) is unknown", left.text);
                left.precedence = 3;
                continue;
            }
            if min <= 3 && self.word("like_regex") {
                if left.predicate {
                    return Err(self.error());
                }
                self.pattern(&mut left)?;
                continue;
            }
            if min <= 3 && self.word("starts") {
                if left.predicate || !self.word("with") || !self.rest().starts_with(['$', '"']) {
                    return Err(self.error());
                }
                left.text.push_str(" starts with ");
                if self.take("$") {
                    if !self.text.starts_with('"') && !self.text.starts_with(|c| !special(c)) {
                        return Err(syntax("syntax error", "$"));
                    }
                    left.text.push('$');
                    string(&mut self.text, &mut left.text)?;
                } else {
                    left.text.push_str(&self.quoted()?);
                }
                left.predicate = true;
                left.precedence = 3;
                continue;
            }
            let Some((op, prec)) = [
                ("||", 1),
                ("&&", 2),
                ("==", 3),
                ("!=", 3),
                ("<>", 3),
                ("<=", 3),
                (">=", 3),
                ("<", 3),
                (">", 3),
                ("+", 4),
                ("-", 4),
                ("*", 5),
                ("/", 5),
                ("%", 5),
            ]
            .into_iter()
            .find(|(op, _)| self.text.starts_with(op)) else {
                break;
            };
            if prec < min {
                break;
            }
            self.text = &self.text[op.len()..];
            let right = self.expression(prec + 1, depth + 1)?;
            if left.predicate != (prec < 3) || right.predicate != (prec < 3) {
                return Err(self.error());
            }
            let op = if op == "<>" { "!=" } else { op };
            let mut text = left.wrap(prec - 1);
            text.push(' ');
            text.push_str(op);
            text.push(' ');
            text.push_str(&right.wrap(prec));
            left = Expr {
                text,
                precedence: prec,
                predicate: prec <= 3,
                number: false,
            };
        }
        Ok(left)
    }
    fn primary(&mut self, depth: usize) -> Result<Expr> {
        let input = self.rest();
        let mut x = if self.take("(") {
            let value = self.expression(0, depth + 1)?;
            self.expect(")")?;
            value
        } else if self.take("+") || self.take("-") {
            let mut operand = self.expression(UNARY, depth + 1)?;
            if operand.predicate {
                return Err(self.error());
            }
            if operand.number {
                if input.starts_with('-') {
                    operand.text = crate::sql::numeric::input(&operand.text)?.negate().output();
                }
                return Ok(operand);
            }
            return Ok(Expr {
                text: format!("{}{}", &input[..1], operand.wrap(UNARY)),
                precedence: UNARY,
                predicate: false,
                number: false,
            });
        } else if self.take("!") || self.word("exists") {
            let negated = input.starts_with('!');
            let negated_exists = negated && self.word("exists");
            self.expect("(")?;
            let operand = self.expression(0, depth + 1)?;
            self.expect(")")?;
            if operand.predicate != (negated && !negated_exists) {
                return Err(self.error());
            }
            let text = if negated_exists {
                format!("!(exists ({}))", operand.text)
            } else if negated {
                format!("!({})", operand.text)
            } else {
                format!("exists ({})", operand.text)
            };
            Expr {
                text,
                predicate: true,
                ..Expr::atom(String::new())
            }
        } else if self.take("$") {
            let mut root = String::from("$");
            if self.text.starts_with('"') || self.text.starts_with(|c| !special(c)) {
                string(&mut self.text, &mut root)?;
            }
            Expr::atom(root)
        } else if self.take("@") {
            if self.filters == 0 {
                return Err(SqlError::new(
                    "42601",
                    "@ is not allowed in root expressions",
                ));
            }
            Expr::atom("@".into())
        } else if self.word("last") {
            if self.subscripts == 0 {
                return Err(SqlError::new(
                    "42601",
                    "LAST is allowed only in array subscripts",
                ));
            }
            Expr::atom("last".into())
        } else if self.text.starts_with('"') {
            Expr::atom(self.quoted()?)
        } else if self
            .text
            .starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            Expr {
                number: true,
                ..Expr::atom(self.number(false)?)
            }
        } else if self.word("true") || self.word("false") || self.word("null") {
            let literal = &input[..input.len() - self.text.len()];
            if !matches!(literal, "true" | "false" | "null") {
                return Err(syntax("syntax error", ""));
            }
            Expr::atom(literal.to_owned())
        } else {
            return Err(self.error());
        };
        while self.rest().starts_with(['.', '[', '?']) {
            self.tick()?;
            if x.number || x.precedence < ATOM || x.predicate {
                x = Expr::atom(format!("({})", x.text));
            }
            if self.take(".") {
                x.text.push('.');
                self.member(&mut x.text)?;
            } else if self.take("[") {
                self.subscripts += 1;
                x.text.push('[');
                if self.take("*") {
                    x.text.push('*')
                } else {
                    loop {
                        let begin = self.expression(0, depth + 1)?;
                        if begin.predicate {
                            return Err(self.error());
                        }
                        x.text.push_str(&begin.text);
                        if self.word("to") {
                            x.text.push_str(" to ");
                            let end = self.expression(0, depth + 1)?;
                            if end.predicate {
                                return Err(self.error());
                            }
                            x.text.push_str(&end.text);
                        }
                        if !self.take(",") {
                            break;
                        }
                        x.text.push(',');
                    }
                }
                self.expect("]")?;
                x.text.push(']');
                self.subscripts -= 1;
            } else {
                self.expect("?")?;
                self.expect("(")?;
                self.filters += 1;
                let pred = self.expression(0, depth + 1)?;
                if !pred.predicate {
                    return Err(self.error());
                }
                self.filters -= 1;
                self.expect(")")?;
                x.text.push_str("?(");
                x.text.push_str(&pred.text);
                x.text.push(')');
            }
            if x.text.len() > 1024 * 1024 {
                return Err(limit());
            }
        }
        Ok(x)
    }
    fn level(&mut self) -> Result<String> {
        if self.word("last") {
            return Ok("last".into());
        }
        let n = self.number(true)?;
        n.parse::<i32>().map(|v| v.to_string()).map_err(|_| {
            SqlError::new(
                "22003",
                format!(r#"value "{n}" is out of range for type integer"#),
            )
        })
    }

    fn member(&mut self, out: &mut String) -> Result<()> {
        if self.take("**") {
            out.push_str("**");
            if self.take("{") {
                let a = self.level()?;
                let b = if self.word("to") {
                    self.level()?
                } else {
                    a.clone()
                };
                self.expect("}")?;
                if a != "0" || b != "last" {
                    out.push('{');
                    out.push_str(&a);
                    if a != b {
                        out.push_str(" to ");
                        out.push_str(&b)
                    }
                    out.push('}');
                }
            }
            return Ok(());
        }
        if self.take("*") {
            out.push('*');
            return Ok(());
        }
        let start = self.rest();
        if start.starts_with('"') {
            return string(&mut self.text, out);
        }
        let name = start.split(special).next().unwrap_or("");
        if name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            let len = name.bytes().take_while(u8::is_ascii_digit).count();
            return Err(syntax("syntax error", &format!(".{}", &name[..len])));
        }
        if !start[name.len()..]
            .trim_start_matches(space)
            .starts_with('(')
        {
            return string(&mut self.text, out);
        }
        let key = name.to_ascii_lowercase();
        let max = match key.as_str() {
            "type" | "size" | "double" | "floor" | "ceiling" | "abs" | "keyvalue" | "bigint"
            | "integer" | "number" | "boolean" | "date" | "string" => 0,
            "datetime" | "time" | "time_tz" | "timestamp" | "timestamp_tz" => 1,
            "decimal" => 2,
            _ => return Err(syntax("syntax error", "(")),
        };
        self.text = &start[name.len()..];
        self.expect("(")?;
        out.push_str(&key);
        out.push('(');
        if !self.take(")") {
            if max == 0 {
                return Err(self.error());
            }
            if key == "datetime" {
                out.push_str(&self.quoted()?)
            } else {
                out.push_str(&self.number(true)?);
                if max == 2 && self.take(",") {
                    out.push(',');
                    if self.take("-") {
                        out.push('-')
                    }
                    out.push_str(&self.number(true)?);
                }
            }
            self.expect(")")?;
        }
        out.push(')');
        Ok(())
    }

    fn pattern(&mut self, x: &mut Expr) -> Result<()> {
        let pattern = self.quoted()?;
        let decode = |text: &str| {
            serde_json::from_str::<String>(text).map_err(|_| syntax("syntax error", ""))
        };
        let flags = if self.word("flag") {
            decode(&self.quoted()?)?
        } else {
            String::new()
        };
        const FLAGS: &str = "ismxq";
        if let Some(c) = flags.chars().find(|c| !FLAGS.contains(*c)) {
            return Err(
                SqlError::new("42601", "invalid input syntax for type jsonpath").detail(format!(
                    "Unrecognized flag character \"{c}\" in LIKE_REGEX predicate."
                )),
            );
        }
        if !flags.contains('q') {
            if flags.contains('x') {
                return Err(SqlError::new(
                    "0A000",
                    r#"XQuery "x" flag (expanded regular expressions) is not implemented"#,
                ));
            }
            crate::sql::text_search_fields::matches("", &decode(&pattern)?)?;
        }
        x.text.push_str(" like_regex ");
        x.text.push_str(&pattern);
        if !flags.is_empty() {
            x.text.push_str(" flag ");
            write_string(
                &FLAGS
                    .chars()
                    .filter(|c| flags.contains(*c))
                    .collect::<String>(),
                &mut x.text,
            );
        }
        x.precedence = 3;
        x.predicate = true;
        Ok(())
    }
}
