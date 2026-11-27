#[derive(Debug, Clone, PartialEq)]
pub struct SqlError {
    pub code: &'static str,
    pub message: String,
    pub position: Option<usize>,
}
pub type Result<T> = std::result::Result<T, SqlError>;
impl SqlError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            position: None,
        }
    }
    pub fn at(mut self, position: usize) -> Self {
        self.position = Some(position);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Type {
    Bool,
    Int4,
    Int8,
    Text,
    Unknown,
}
impl Type {
    pub fn named(name: &str) -> Result<Self> {
        match name {
            "bool" | "boolean" => Ok(Self::Bool),
            "int" | "integer" | "int4" => Ok(Self::Int4),
            "bigint" | "int8" => Ok(Self::Int8),
            "text" => Ok(Self::Text),
            _ => Err(SqlError::new(
                "42704",
                format!("type \"{name}\" does not exist"),
            )),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int4 => "int4",
            Self::Int8 => "int8",
            Self::Text | Self::Unknown => "text",
        }
    }
    pub fn oid(self) -> i32 {
        match self {
            Self::Bool => 16,
            Self::Int4 => 23,
            Self::Int8 => 20,
            Self::Text | Self::Unknown => 25,
        }
    }
    pub fn size(self) -> i16 {
        match self {
            Self::Bool => 1,
            Self::Int4 => 4,
            Self::Int8 => 8,
            _ => -1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Null,
    Bool(bool),
    Integer(i64),
    Text(String),
}
impl Value {
    pub fn wire(&self) -> Option<String> {
        match self {
            Self::Null => None,
            Self::Bool(v) => Some(if *v { "t" } else { "f" }.into()),
            Self::Integer(v) => Some(v.to_string()),
            Self::Text(v) => Some(v.clone()),
        }
    }
    pub fn bytes(&self) -> usize {
        match self {
            Self::Text(s) => s.len() + 24,
            _ => 24,
        }
    }
}

pub fn boolean(input: &str) -> Result<bool> {
    let normalized = input.trim().to_ascii_lowercase();
    let value = normalized.as_str();
    if value == "1" {
        return Ok(true);
    }
    if value == "0" {
        return Ok(false);
    }
    if !value.is_empty() {
        let yes = ["true", "yes", "on"]
            .iter()
            .any(|word| word.starts_with(value));
        let no = ["false", "no", "off"]
            .iter()
            .any(|word| word.starts_with(value));
        if yes != no {
            return Ok(yes);
        }
    }
    Err(SqlError::new(
        "22P02",
        format!("invalid input syntax for type boolean: \"{input}\""),
    ))
}

pub fn cast(value: Value, source: Type, target: Type) -> Result<Value> {
    if value == Value::Null {
        return Ok(value);
    }
    let result = match (value, target) {
        (Value::Text(s), Type::Bool) => Value::Bool(boolean(&s)?),
        (Value::Integer(i), Type::Bool) => Value::Bool(i != 0),
        (Value::Bool(b), Type::Text) => Value::Text(b.to_string()),
        (Value::Integer(i), Type::Text) => Value::Text(i.to_string()),
        (Value::Bool(b), Type::Int4 | Type::Int8) => Value::Integer(i64::from(b)),
        (Value::Text(s), Type::Int4 | Type::Int8) => {
            Value::Integer(s.trim().parse().map_err(|_| {
                SqlError::new(
                    "22P02",
                    format!("invalid input syntax for type {}: \"{s}\"", target.name()),
                )
            })?)
        }
        (v, t)
            if source == t
                || source == Type::Unknown
                || matches!(
                    (source, t),
                    (Type::Int4, Type::Int8) | (Type::Int8, Type::Int4)
                ) =>
        {
            v
        }
        _ => {
            return Err(SqlError::new(
                "42846",
                format!("cannot cast type {} to {}", source.name(), target.name()),
            ));
        }
    };
    if target == Type::Int4 {
        if let Value::Integer(i) = result {
            i32::try_from(i).map_err(|_| SqlError::new("22003", "integer out of range"))?;
        }
    }
    Ok(result)
}
