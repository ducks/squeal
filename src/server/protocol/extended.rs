use crate::sql::{self, Column, PreparedStatement, SqlError, Type, Value};

type Result<T> = std::result::Result<T, SqlError>;
const MAX_PARAMETERS: usize = 128;

fn malformed(message: &str) -> SqlError {
    SqlError::new("08P01", message)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.0.len() {
            return Err(malformed("truncated extended-query message"));
        }
        let (value, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(value)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<usize> {
        Ok(u16::from_be_bytes(self.bytes(2)?.try_into().expect("checked width")) as usize)
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(
            self.bytes(4)?.try_into().expect("checked width"),
        ))
    }
    fn string(&mut self) -> Result<&'a str> {
        let length = self
            .0
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| malformed("missing string terminator"))?;
        let value = self.bytes(length)?;
        self.bytes(1)?;
        std::str::from_utf8(value)
            .map_err(|_| SqlError::new("22021", "message string is not valid UTF8"))
    }
    fn finish(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(malformed("trailing data in extended-query message"))
        }
    }
    fn formats(&mut self, input: bool) -> Result<Vec<i16>> {
        let count = self.u16()?;
        if count > MAX_PARAMETERS {
            return Err(SqlError::new("54000", "format count limit exceeded"));
        }
        let mut formats = Vec::with_capacity(count);
        for _ in 0..count {
            let format = self.u16()?;
            if input && format > 1 {
                return Err(SqlError::new("22023", "unsupported format code"));
            }
            formats.push(format as i16);
        }
        Ok(formats)
    }
}

fn unnamed(name: &str) -> Result<()> {
    if name.is_empty() {
        Ok(())
    } else {
        Err(SqlError::new(
            "0A000",
            "named statements and portals are not supported yet",
        ))
    }
}

fn expand_formats(formats: &[i16], count: usize) -> Result<Vec<i16>> {
    match formats.len() {
        0 => Ok(vec![0; count]),
        1 => Ok(vec![formats[0]; count]),
        n if n == count => Ok(formats.to_vec()),
        _ => Err(malformed("format count does not match value count")),
    }
}

fn type_oid(oid: i32) -> Result<Type> {
    match oid {
        0 => Ok(Type::Unknown),
        16 => Ok(Type::Bool),
        23 => Ok(Type::Int4),
        20 => Ok(Type::Int8),
        25 => Ok(Type::Text),
        _ => Err(SqlError::new(
            "0A000",
            format!("parameter type OID {oid} is not supported"),
        )),
    }
}

fn text(bytes: &[u8]) -> Result<&str> {
    let value = std::str::from_utf8(bytes)
        .map_err(|_| SqlError::new("22021", "parameter is not valid UTF8"))?;
    if value.contains('\0') {
        return Err(SqlError::new("22021", "parameter contains a zero byte"));
    }
    Ok(value)
}

fn decode(bytes: &[u8], ty: Type, format: i16) -> Result<Value> {
    if format == 0 {
        return sql::decode_text_value(text(bytes)?, ty);
    }
    match (ty, bytes.len()) {
        (Type::Bool, 1) => Ok(Value::Bool(bytes[0] != 0)),
        (Type::Int4, 4) => Ok(Value::Integer(i32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ) as i64)),
        (Type::Int8, 8) => Ok(Value::Integer(i64::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Text, _) => Ok(Value::Text(text(bytes)?.to_owned())),
        _ => Err(SqlError::new(
            if bytes.len() < ty.size() as usize {
                "08P01"
            } else {
                "22P03"
            },
            "invalid binary parameter length",
        )),
    }
}

pub(super) fn encode(value: &Value, ty: Type, format: i16) -> Result<Option<Vec<u8>>> {
    if format == 0 {
        return Ok(value.wire().map(String::into_bytes));
    }
    Ok(match (value, ty) {
        (Value::Null, _) => None,
        (Value::Bool(value), Type::Bool) => Some(vec![u8::from(*value)]),
        (Value::Integer(value), Type::Int4) => Some(
            i32::try_from(*value)
                .map_err(|_| SqlError::new("XX000", "invalid int4 result"))?
                .to_be_bytes()
                .to_vec(),
        ),
        (Value::Integer(value), Type::Int8) => Some(value.to_be_bytes().to_vec()),
        (Value::Text(value), Type::Text) => Some(value.as_bytes().to_vec()),
        _ => return Err(SqlError::new("XX000", "result type does not match value")),
    })
}

struct Portal {
    statement: PreparedStatement,
    values: Vec<Value>,
    formats: Vec<i16>,
    completed: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    statement: Option<PreparedStatement>,
    portal: Option<Portal>,
    pub discard: bool,
}

pub(super) enum Reply {
    Complete(u8),
    Description {
        parameters: Option<Vec<Type>>,
        columns: Vec<Column>,
        formats: Vec<i16>,
    },
    Executed {
        output: sql::Output,
        formats: Vec<i16>,
        notice: Option<SqlError>,
    },
    Nothing,
}

impl State {
    pub fn clear_portal(&mut self) {
        self.portal = None;
    }
    pub fn simple_query(&mut self) {
        self.statement = None;
        self.portal = None;
    }
    pub fn reap(&mut self, session: &mut sql::Session) {
        if session.take_transaction_ended() {
            self.portal = None;
        }
    }
    pub fn fail(&mut self, session: &mut sql::Session) {
        session.extended_error();
        self.portal = None;
        self.discard = true;
    }
    pub async fn handle(
        &mut self,
        tag: u8,
        data: &[u8],
        session: &mut sql::Session,
    ) -> Result<Reply> {
        let mut reader = Reader(data);
        match tag {
            b'P' => {
                unnamed(reader.string()?)?;
                self.statement = None;
                let query = reader.string()?;
                let count = reader.u16()?;
                if count > MAX_PARAMETERS {
                    return Err(SqlError::new("54000", "parameter count limit exceeded"));
                }
                let mut types = Vec::with_capacity(count);
                for _ in 0..count {
                    types.push(type_oid(reader.i32()?)?);
                }
                reader.finish()?;
                self.statement = Some(session.prepare_statement(query, &types).await?);
                Ok(Reply::Complete(b'1'))
            }
            b'B' => {
                unnamed(reader.string()?)?;
                unnamed(reader.string()?)?;
                self.portal = None;
                let statement = self.statement.as_ref().ok_or_else(|| {
                    SqlError::new("26000", "unnamed prepared statement does not exist")
                })?;
                if !statement.is_transaction_exit() {
                    session.start_extended_command().await?;
                }
                let formats = reader.formats(true)?;
                let count = reader.u16()?;
                if count != statement.parameter_types().len() {
                    return Err(malformed(
                        "bind parameter count does not match prepared statement",
                    ));
                }
                let formats = expand_formats(&formats, count)?;
                let mut values = Vec::with_capacity(count);
                for (ty, format) in statement.parameter_types().iter().zip(formats) {
                    let length = reader.i32()?;
                    values.push(if length == -1 {
                        Value::Null
                    } else {
                        if length < 0 {
                            return Err(malformed("invalid parameter length"));
                        }
                        decode(reader.bytes(length as usize)?, *ty, format)?
                    });
                }
                let formats = expand_formats(&reader.formats(false)?, statement.describe().len())?;
                reader.finish()?;
                statement.validate_parameters(&values)?;
                self.portal = Some(Portal {
                    statement: statement.clone(),
                    values,
                    formats,
                    completed: None,
                });
                Ok(Reply::Complete(b'2'))
            }
            b'D' => {
                let kind = reader.byte()?;
                unnamed(reader.string()?)?;
                reader.finish()?;
                match kind {
                    b'S' => {
                        let statement = self.statement.as_ref().ok_or_else(|| {
                            SqlError::new("26000", "unnamed prepared statement does not exist")
                        })?;
                        let columns = statement.describe();
                        if session.status() != b'E' || !columns.is_empty() {
                            session.start_extended_command().await?;
                        }
                        Ok(Reply::Description {
                            parameters: Some(statement.parameter_types().to_vec()),
                            formats: vec![0; columns.len()],
                            columns,
                        })
                    }
                    b'P' => {
                        let portal = self.portal.as_ref().ok_or_else(|| {
                            SqlError::new("34000", "unnamed portal does not exist")
                        })?;
                        if session.status() != b'E' || !portal.statement.describe().is_empty() {
                            session.start_extended_command().await?;
                        }
                        Ok(Reply::Description {
                            parameters: None,
                            columns: portal.statement.describe(),
                            formats: portal.formats.clone(),
                        })
                    }
                    _ => Err(malformed("invalid Describe target")),
                }
            }
            b'E' => {
                unnamed(reader.string()?)?;
                let max_rows = reader.i32()?;
                reader.finish()?;
                if max_rows != 0 {
                    return Err(SqlError::new(
                        "0A000",
                        "portal suspension is not supported yet",
                    ));
                }
                let portal = self
                    .portal
                    .as_mut()
                    .ok_or_else(|| SqlError::new("34000", "unnamed portal does not exist"))?;
                if let Some(tag) = &portal.completed {
                    if !tag.is_empty() && !tag.starts_with("SELECT ") {
                        return Err(SqlError::new("55000", "portal cannot be run"));
                    }
                    return Ok(Reply::Executed {
                        output: sql::Output {
                            columns: vec![],
                            rows: vec![],
                            tag: tag.clone(),
                        },
                        formats: vec![],
                        notice: None,
                    });
                }
                let (output, notice) = session
                    .execute_prepared(&portal.statement, &portal.values)
                    .await?;
                if !output.rows.is_empty()
                    && portal.formats.iter().any(|format| ![0, 1].contains(format))
                {
                    return Err(SqlError::new("22023", "unsupported result format code"));
                }
                portal.completed = Some(if output.tag.starts_with("SELECT ") {
                    "SELECT 0".into()
                } else {
                    output.tag.clone()
                });
                Ok(Reply::Executed {
                    output,
                    formats: portal.formats.clone(),
                    notice,
                })
            }
            b'C' => {
                let kind = reader.byte()?;
                unnamed(reader.string()?)?;
                reader.finish()?;
                match kind {
                    b'S' => self.statement = None,
                    b'P' => self.portal = None,
                    _ => return Err(malformed("invalid Close target")),
                }
                Ok(Reply::Complete(b'3'))
            }
            b'H' => {
                reader.finish()?;
                Ok(Reply::Nothing)
            }
            _ => Err(SqlError::new("0A000", "unsupported frontend message")),
        }
    }
}
