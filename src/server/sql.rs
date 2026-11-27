#[derive(Debug, PartialEq)]
pub struct SqlError {
    pub code: &'static str,
    pub message: &'static str,
}

pub enum Statement {
    SelectInteger(String),
}

pub enum Plan {
    Integer(i64),
}

pub struct Value {
    pub text: String,
    pub oid: i32,
    pub size: i16,
}

pub fn parse(query: &str) -> Result<Statement, SqlError> {
    let query = query
        .trim()
        .strip_suffix(';')
        .unwrap_or(query.trim())
        .trim();
    let Some((keyword, expression)) = query.split_once(char::is_whitespace) else {
        return Err(SqlError {
            code: "42601",
            message: "expected SELECT and an integer literal",
        });
    };
    if !keyword.eq_ignore_ascii_case("select") {
        return Err(SqlError {
            code: "0A000",
            message: "statement is not supported",
        });
    }
    let expression = expression.trim();
    let digits = expression.strip_prefix(['+', '-']).unwrap_or(expression);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(SqlError {
            code: "0A000",
            message: "only integer literal expressions are supported",
        });
    }
    Ok(Statement::SelectInteger(expression.into()))
}

pub fn bind(statement: Statement) -> Result<Plan, SqlError> {
    match statement {
        Statement::SelectInteger(text) => text.parse().map(Plan::Integer).map_err(|_| SqlError {
            code: "22003",
            message: "integer literal is outside the supported int8 range",
        }),
    }
}

pub fn execute(plan: Plan) -> Value {
    match plan {
        Plan::Integer(value) => {
            let (oid, size) = if i32::try_from(value).is_ok() {
                (23, 4)
            } else {
                (20, 8)
            };
            Value {
                text: value.to_string(),
                oid,
                size,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_boundaries_and_unsupported_expressions() {
        for (query, text, oid) in [
            ("SELECT +42;", "42", 23),
            ("select -2147483649", "-2147483649", 20),
        ] {
            let result = execute(bind(parse(query).unwrap()).unwrap());
            assert_eq!((result.text.as_str(), result.oid), (text, oid));
        }
        assert_eq!(
            bind(parse("select 9223372036854775808").unwrap())
                .err()
                .unwrap()
                .code,
            "22003"
        );
        for query in [
            "SELECT 1 + 2",
            "SELECT 1; SELECT 2",
            "CREATE TABLE x (a int)",
        ] {
            assert!(parse(query).is_err());
        }
    }
}
