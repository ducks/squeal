#[cfg(test)]
mod prepared_path_tests;

use crate::sql::{self, Column, PreparedStatement, SqlError, Type, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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

// FunctionCall is a standalone request. A statement error must not wait
// for the extended protocol's Sync before reporting ReadyForQuery.
pub(super) async fn function_call(data: &[u8], session: &mut sql::Session) -> Result<Vec<u8>> {
    use Type::{Bytea, Int4, Int8, Oid};
    let mut r = Reader(data);
    let oid = r.i32()?;
    let formats = r.formats(true)?;
    let count = r.u16()?;
    if count > MAX_PARAMETERS {
        return Err(SqlError::new("54000", "argument count limit exceeded"));
    }
    let formats = expand_formats(&formats, count)?;
    let mut raw = Vec::with_capacity(count);
    for _ in 0..count {
        raw.push(match r.i32()? {
            -1 => None,
            n if n >= 0 => Some(r.bytes(n as usize)?),
            _ => return Err(malformed("invalid function argument size")),
        });
    }
    let result_format = r.u16()?;
    if result_format > 1 {
        return Err(SqlError::new("22023", "unsupported function result format"));
    }
    r.finish()?;
    // Only the binary LO operations exposed by libpq are supported.
    let (name, params): (&str, &[Type]) = match oid {
        715 => ("lo_create", &[Oid]),
        957 => ("lo_creat", &[Int4]),
        952 => ("lo_open", &[Oid, Int4]),
        953 => ("lo_close", &[Int4]),
        954 => ("loread", &[Int4, Int4]),
        955 => ("lowrite", &[Int4, Bytea]),
        956 => ("lo_lseek", &[Int4, Int4, Int4]),
        958 => ("lo_tell", &[Int4]),
        964 => ("lo_unlink", &[Oid]),
        1004 => ("lo_truncate", &[Int4, Int4]),
        3170 => ("lo_lseek64", &[Int4, Int8, Int4]),
        3171 => ("lo_tell64", &[Int4]),
        3172 => ("lo_truncate64", &[Int4, Int8]),
        _ => return Err(SqlError::new("0A000", "unsupported FunctionCall operation")),
    };
    if count != params.len() {
        return Err(malformed("wrong number of arguments for function"));
    }
    if result_format != 1 || formats.iter().any(|f| *f != 1) {
        return Err(SqlError::new(
            "0A000",
            "only binary FunctionCall is supported",
        ));
    }
    let context = session.evaluation_context();
    let args = raw
        .into_iter()
        .zip(params)
        .map(|(raw, &ty)| {
            Ok((
                match raw {
                    Some(bytes) => decode_with_relations(bytes, ty, 1, None, context)?,
                    None => Value::Null,
                },
                ty,
            ))
        })
        .collect::<Result<_>>()?;
    let output = session.fast_call(name, args).await?;
    let value = encode(&output.rows[0][0], output.columns[0].ty, 1, context)?;
    let mut reply = Vec::new();
    reply.extend_from_slice(&value.as_ref().map_or(-1, |v| v.len() as i32).to_be_bytes());
    if let Some(bytes) = value {
        reply.extend(bytes);
    }
    Ok(reply)
}

fn name_limit(name: &str) -> Result<()> {
    if name.len() <= 1024 {
        Ok(())
    } else {
        Err(SqlError::new(
            "54000",
            "statement or portal name limit exceeded",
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
    if let Some(d) = sql::domains::ALL.into_iter().find(|d| d.oid() == oid) {
        return Ok(Type::Domain(d));
    }
    if let Some(k) = sql::reg_alias::alias(oid) {
        return Ok(Type::Registered(k));
    }
    if let Some(k) = sql::discovery::KINDS.into_iter().find(|k| k.oid() == oid) {
        return Ok(Type::Scalar(k));
    }
    if let Some(element) = sql::array::Element::ALL.iter().find(|e| e.oid() == oid) {
        return Ok(Type::Array(*element));
    }
    match oid {
        0 => Ok(Type::Unknown),
        16 => Ok(Type::Bool),
        21 => Ok(Type::Int2),
        23 => Ok(Type::Int4),
        20 => Ok(Type::Int8),
        25 => Ok(Type::Text),
        1043 => Ok(Type::Varchar(None)),
        1266 => Ok(Type::Timetz(None)),
        1114 => Ok(Type::Timestamp(None)),
        1184 => Ok(Type::Timestamptz(None)),
        700 => Ok(Type::Float4),
        701 => Ok(Type::Float8),
        1700 => Ok(Type::Numeric),
        3614 => Ok(Type::TsVector),
        3615 => Ok(Type::TsQuery),
        1560 => Ok(Type::Bit(None)),
        1562 => Ok(Type::Varbit(None)),
        2970 => Ok(Type::TxidSnapshot),
        3220 => Ok(Type::PgLsn),
        2950 => Ok(Type::Uuid),
        3904 => Ok(Type::Int4Range),
        4451 => Ok(Type::Int4MultiRange),
        4532 => Ok(sql::ranges::multirange::NUMERIC),
        3906 | 3908 | 3910 | 3912 | 3926 => Ok(Type::Range(
            sql::ranges::KINDS
                .into_iter()
                .find(|kind| kind.oid() == oid)
                .expect("range OID"),
        )),
        3831 => Ok(Type::AnyRange),
        3500 => Ok(Type::AnyEnum),
        17 => Ok(Type::Bytea),
        114 => Ok(Type::Json),
        3802 => Ok(Type::Jsonb),
        1082 => Ok(Type::Date),
        869 => Ok(Type::Inet),
        26 => Ok(Type::Oid),
        24 => Ok(Type::Regproc),
        2205 => Ok(Type::Regclass),
        4089 => Ok(Type::Regnamespace),
        2206 => Ok(Type::Regtype),
        19 => Ok(Type::Name),
        18 => Ok(Type::Char),
        194 => Ok(Type::PgNodeTree),
        2275 => Ok(Type::Cstring),
        2277 => Ok(Type::AnyArray),
        2283 => Ok(Type::AnyElement),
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
        return Err(SqlError::new(
            "22021",
            "invalid byte sequence for encoding \"UTF8\": 0x00",
        ));
    }
    Ok(value)
}

#[cfg(test)]
fn decode(bytes: &[u8], ty: Type, format: i16) -> Result<Value> {
    decode_with_relations(bytes, ty, format, None, sql::EvaluationContext::default())
}

fn decode_with_relations(
    bytes: &[u8],
    ty: Type,
    format: i16,
    relations: Option<&sql::regclass::RelationNames>,
    context: sql::EvaluationContext<'_>,
) -> Result<Value> {
    if let Type::Halfvec(identity) = ty {
        if !relations.is_some_and(|names| identity.registered(&names.enums)) {
            return Err(SqlError::new(
                "42704",
                "halfvec type identity no longer exists",
            ));
        }
        let value = if format == 0 {
            let value = sql::halfvec::input(text(bytes)?)?;
            value.check_dimensions(identity.dimensions)?;
            value
        } else {
            sql::halfvec::decode_with_modifier(bytes, identity.dimensions)?
        };
        return Ok(Value::Halfvec(value));
    }
    if let Type::Vector(identity) = ty {
        if !relations.is_some_and(|names| identity.registered(&names.enums)) {
            return Err(SqlError::new(
                "42704",
                "vector type identity no longer exists",
            ));
        }
        let value = if format == 0 {
            let value = sql::vector::input(text(bytes)?)?;
            value.check_dimensions(identity.dimensions)?;
            value
        } else {
            sql::vector::decode_with_modifier(bytes, identity.dimensions)?
        };
        return Ok(Value::Vector(value));
    }
    if let Type::Hstore(oid) = ty {
        if relations.and_then(|names| names.enums.hstore_oid()) != Some(oid) {
            return Err(SqlError::new(
                "42704",
                format!("hstore type with OID {oid} does not exist"),
            ));
        }
        let value = if format == 0 {
            sql::hstore::input(text(bytes)?)?
        } else {
            sql::hstore::decode(bytes)?
        };
        return Ok(Value::Hstore(oid, value));
    }
    if let (Type::Timetz(p), 0) = (ty, format) {
        return Ok(Value::Timetz(sql::timetz::input(text(bytes)?, p, context)?));
    }
    if matches!(ty, Type::Timestamptz(_)) && format == 0 {
        return Ok(Value::Timestamptz(sql::timestamptz::input_with_context(
            text(bytes)?,
            context,
        )?));
    }
    if (matches!(ty, Type::Registered(_) | Type::Regtype | Type::Regnamespace) && format == 0)
        || matches!(ty, Type::Array(sql::array::Element::Enum(..)))
    {
        let context = if let Some(relations) = relations {
            context.with_relations(relations)
        } else {
            context
        };
        if let Type::Array(element) = ty {
            if format == 0 {
                return sql::decode_text_value(text(bytes)?, ty, context);
            }
            return Ok(Value::Array(Box::new(sql::array::decode_with_context(
                bytes, element, context,
            )?)));
        }
        if let Type::Registered(k) = ty {
            return k
                .input(text(bytes)?, context)
                .map(|oid| Value::Registered(k, oid));
        }
        if ty == Type::Regnamespace {
            return Ok(Value::Namespace(sql::regtype::namespace_input(
                text(bytes)?,
                context,
            )?));
        }
        return Ok(Value::TypeOid(sql::regtype::input(text(bytes)?, context)?));
    }
    if ty == Type::Regclass && format == 0 {
        return Ok(Value::Relation(sql::regclass::input_with_path(
            text(bytes)?,
            relations,
            context.search_path,
        )?));
    }
    if let Type::Enum(oid) = ty {
        let registry = relations
            .map(|r| &r.enums)
            .unwrap_or_else(|| sql::enums::empty_registry());
        return Ok(Value::Enum(sql::enums::input_with_path(
            text(bytes)?,
            oid,
            registry,
            context.search_path,
        )?));
    }
    if let Type::Range(kind) = ty {
        if format == 0 {
            return kind.input(text(bytes)?, context);
        }
        return kind.decode(bytes, |data| {
            decode_with_relations(data, kind.subtype(), 1, relations, context)
        });
    }
    if format == 0 {
        return sql::decode_text_value(text(bytes)?, ty, context);
    }
    match (ty, bytes.len()) {
        (Type::Int4Range, _) => Ok(Value::Int4Range(sql::int4range::Int4Range::from_binary(
            bytes,
        )?)),
        (Type::AnyEnum, _) => Err(SqlError::new(
            "42883",
            "no binary input function available for type anyenum",
        )),
        (Type::AnyRange | Type::AnyElement, _) => Err(SqlError::new(
            "42883",
            format!("no binary input function available for type {}", ty.name()),
        )),
        (Type::AnyArray, _) => Err(SqlError::new(
            "0A000",
            "cannot accept a value of type anyarray",
        )),
        (Type::Array(element), _) => {
            Ok(Value::Array(Box::new(sql::array::decode(bytes, element)?)))
        }
        (sql::jsonpath::TYPE, _) => {
            let Some((&version, payload)) = bytes.split_first() else {
                return Err(SqlError::new("08P01", "insufficient data left in message"));
            };
            if version != 1 {
                return Err(SqlError::new(
                    "XX000",
                    format!("unsupported jsonpath version number: {version}"),
                ));
            }
            sql::decode_text_value(text(payload)?, ty, context)
        }
        (sql::tid::TYPE, _) => sql::tid::decode(bytes),
        (sql::txid::XID, 4) => Ok(Value::Scalar(
            sql::discovery::Kind::Xid,
            u32::from_be_bytes(bytes.try_into().unwrap()).to_string(),
        )),
        (sql::txid::XID8, 8) => Ok(Value::Scalar(
            sql::discovery::Kind::Xid8,
            u64::from_be_bytes(bytes.try_into().unwrap()).to_string(),
        )),
        (sql::txid::PG_SNAPSHOT, _) => match sql::txid::decode(bytes)? {
            Value::Text(s) => Ok(Value::Scalar(sql::discovery::Kind::PgSnapshot, s)),
            _ => unreachable!(),
        },
        (Type::Domain(_) | Type::Any | Type::Scalar(_), _) => {
            Err(SqlError::new("0A000", "binary scalar input is unsupported"))
        }
        (Type::Inet, _) => Ok(Value::Inet(sql::inet::decode(bytes)?)),
        (Type::Json, _) => sql::decode_text_value(text(bytes)?, ty, context),
        (Type::Jsonb, _) => {
            let Some((&version, payload)) = bytes.split_first() else {
                return Err(SqlError::new("08P01", "insufficient data left in message"));
            };
            if version != 1 {
                return Err(SqlError::new(
                    "XX000",
                    format!("unsupported jsonb version number {version}"),
                ));
            }
            sql::decode_text_value(text(payload)?, ty, context)
        }
        (Type::Date, 4) => {
            let value = i32::from_be_bytes(bytes.try_into().expect("checked width"));
            if !sql::date::valid(value) {
                return Err(SqlError::new("22008", "date out of range"));
            }
            Ok(Value::Date(value))
        }
        (Type::Bytea, _) => Ok(Value::Bytes(bytes.to_vec())),
        (Type::Bool, 1) => Ok(Value::Bool(bytes[0] != 0)),
        (Type::Char, 1) => Ok(Value::Byte(bytes[0])),
        (Type::Int2, 2) => Ok(Value::Integer(i16::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ) as i64)),
        (Type::Int4, 4) => Ok(Value::Integer(i32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ) as i64)),
        (Type::Oid, 4) => Ok(Value::Integer(u32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ) as i64)),
        (Type::Registered(k), 4) => Ok(Value::Registered(
            k,
            u32::from_be_bytes(bytes.try_into().unwrap()),
        )),
        (Type::Regnamespace, 4) => Ok(Value::Namespace(u32::from_be_bytes(
            bytes.try_into().unwrap(),
        ))),
        (Type::Regtype, 4) => Ok(Value::TypeOid(u32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Regclass, 4) => Ok(Value::Relation(u32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Regproc, 4) => Ok(Value::Procedure(u32::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Int8, 8) => Ok(Value::Integer(i64::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Bit(_) | Type::Varbit(_), _) => sql::bits::decode(bytes),
        (Type::TxidSnapshot, _) => sql::txid::decode(bytes),
        (Type::PgLsn, 8) => Ok(Value::PgLsn(u64::from_be_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Uuid, 16) => Ok(Value::Uuid(sql::uuid::Uuid::from_bytes(
            bytes.try_into().expect("checked width"),
        ))),
        (Type::Uuid, _) => Err(SqlError::new(
            if bytes.len() < 16 { "08P01" } else { "22P03" },
            if bytes.len() < 16 {
                "insufficient data left in message"
            } else {
                "invalid binary uuid length"
            },
        )),
        (Type::TsQuery, _) => Ok(Value::TsQuery(sql::tsquery::from_binary(bytes)?)),
        (Type::TsVector, _) => Err(SqlError::new(
            "0A000",
            "binary tsvector parameters are not supported",
        )),
        (Type::Numeric, _) => Err(SqlError::new(
            "0A000",
            "binary numeric parameters are not supported",
        )),
        (Type::Float4, 4) => Ok(Value::Float4(sql::float4::Float4::from_bits(
            u32::from_be_bytes(bytes.try_into().expect("four bytes")),
        ))),
        (Type::Float8, 8) => Ok(Value::Float8(sql::float8::Float8::from_bits(
            u64::from_be_bytes(bytes.try_into().expect("checked width")),
        ))),
        (Type::Timetz(p), 12) => {
            let micros = i64::from_be_bytes(bytes[..8].try_into().expect("eight timestamp bytes"));
            let west = i32::from_be_bytes(bytes[8..].try_into().expect("four offset bytes"));
            let east = west
                .checked_neg()
                .ok_or_else(|| SqlError::new("22009", "time zone displacement out of range"))?;
            Ok(Value::Timetz(
                sql::timetz::TimeTz { micros, east }.round(p)?,
            ))
        }
        (Type::Timestamp(_), 8) => {
            let value = i64::from_be_bytes(bytes.try_into().expect("checked width"));
            if !sql::timestamp::valid_input(value) {
                return Err(SqlError::new("22008", "timestamp out of range"));
            }
            Ok(Value::Timestamp(value))
        }
        (Type::Timestamptz(_), 8) => {
            let value = i64::from_be_bytes(bytes.try_into().expect("checked width"));
            sql::timestamptz::validate_input(value)?;
            Ok(Value::Timestamptz(value))
        }
        (Type::Text | Type::Varchar(_) | Type::Cstring, _) => {
            Ok(Value::Text(text(bytes)?.to_owned()))
        }
        (Type::Name, _) => {
            let name = text(bytes)?;
            if name.len() >= 64 {
                return Err(SqlError::new("42622", "identifier too long")
                    .detail("Identifier must be less than 64 characters."));
            }
            Ok(Value::Text(name.to_owned()))
        }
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

fn encode_multirange(
    parts: &[Value],
    component: Type,
    context: sql::EvaluationContext,
) -> Result<Vec<u8>> {
    let mut out = (parts.len() as i32).to_be_bytes().to_vec();
    for part in parts {
        let bytes = encode(part, component, 1, context)?
            .ok_or_else(|| SqlError::new("XX000", "null multirange component"))?;
        out.extend_from_slice(&(bytes.len() as i32).to_be_bytes());
        out.extend(bytes);
    }
    Ok(out)
}

pub(super) fn encode(
    value: &Value,
    ty: Type,
    format: i16,
    context: sql::EvaluationContext,
) -> Result<Option<Vec<u8>>> {
    if let Value::RawText(b) = value {
        return Ok(Some(b.clone()));
    }
    if format == 0 {
        return Ok(value.wire_with_context(context).map(String::into_bytes));
    }
    if matches!(ty, Type::AnyRange | Type::AnyEnum | Type::AnyElement) {
        return Err(SqlError::new(
            "42883",
            format!("no binary output function available for type {}", ty.name()),
        ));
    }
    Ok(match (value, ty) {
        (Value::Tid(b, o), sql::tid::TYPE) => Some(sql::tid::binary(*b, *o)),
        (Value::Scalar(sql::discovery::Kind::JsonPath, path), sql::jsonpath::TYPE) => {
            let mut bytes = Vec::with_capacity(path.len() + 1);
            bytes.push(1);
            bytes.extend_from_slice(path.as_bytes());
            Some(bytes)
        }
        (Value::Scalar(_, s), sql::txid::XID) => {
            Some((sql::txid::number(s)? as u32).to_be_bytes().to_vec())
        }
        (Value::Scalar(_, s), sql::txid::XID8) => {
            Some(sql::txid::number(s)?.to_be_bytes().to_vec())
        }
        (Value::Scalar(_, s), sql::txid::PG_SNAPSHOT) => Some(sql::txid::encode(s)?),
        (Value::Scalar(..), _) => {
            return Err(SqlError::new(
                "0A000",
                "binary scalar output is unsupported",
            ));
        }
        (Value::Null, _) => None,
        (Value::Record(record), Type::Record | Type::Composite(_)) => {
            Some(record.binary(|ty, value| encode(value, ty, 1, context))?)
        }
        (Value::Bool(value), Type::Bool) => Some(vec![u8::from(*value)]),
        (Value::Byte(value), Type::Char) => Some(vec![*value]),
        (Value::Relation(value), Type::Regclass) => Some(value.to_be_bytes().to_vec()),
        (Value::Registered(_, value), Type::Registered(_)) => Some(value.to_be_bytes().to_vec()),
        (Value::Namespace(value), Type::Regnamespace) => Some(value.to_be_bytes().to_vec()),
        (Value::TypeOid(value), Type::Regtype) => Some(value.to_be_bytes().to_vec()),
        (Value::Procedure(value), Type::Regproc) => Some(value.to_be_bytes().to_vec()),
        (Value::Integer(value), Type::Int4) => Some(
            i32::try_from(*value)
                .map_err(|_| SqlError::new("XX000", "invalid int4 result"))?
                .to_be_bytes()
                .to_vec(),
        ),
        (Value::Integer(value), Type::Int2) => Some(
            i16::try_from(*value)
                .map_err(|_| SqlError::new("XX000", "invalid int2 result"))?
                .to_be_bytes()
                .to_vec(),
        ),
        (Value::Integer(value), Type::Int8) => Some(value.to_be_bytes().to_vec()),
        (Value::Numeric(value), Type::Numeric | Type::NumericModified { .. }) => {
            Some(value.binary())
        }
        (Value::TsVector(value), Type::TsVector) => Some(value.binary()),
        (Value::TsQuery(value), Type::TsQuery) => Some(value.binary()),
        (Value::Bits(value), Type::Bit(_) | Type::Varbit(_)) => Some(sql::bits::encode(value)),
        (Value::Text(text), Type::TxidSnapshot) => Some(sql::txid::encode(text)?),
        (Value::PgLsn(value), Type::PgLsn) => Some(value.to_be_bytes().to_vec()),
        (Value::Uuid(value), Type::Uuid) => Some(value.binary()),
        (Value::Halfvec(value), Type::Halfvec(_)) => Some(value.encode()),
        (Value::Vector(value), Type::Vector(_)) => Some(value.encode()),
        (Value::Hstore(id, value), Type::Hstore(oid)) if *id == oid => Some(value.encode()),
        (Value::MultiRange(parts), Type::MultiRange(kind)) => Some(encode_multirange(
            parts,
            Type::Range(kind.range()),
            context,
        )?),
        (Value::Int4MultiRange(_), Type::Int4MultiRange) => {
            let parts = sql::ranges::multirange::components(value.clone())?;
            Some(encode_multirange(&parts, Type::Int4Range, context)?)
        }
        (Value::Range(value), Type::Range(kind)) if value.kind == kind => {
            Some(value.binary(|v| {
                encode(v, kind.subtype(), 1, context)
                    .map(|data| data.expect("non-null range bound"))
            })?)
        }
        (Value::Int4Range(value), Type::Int4Range) => Some(value.binary()),
        (Value::Enum(value), Type::Enum(oid)) if value.oid == oid => {
            Some(value.label.as_bytes().to_vec())
        }
        (Value::Float4(value), Type::Float4) => Some(value.bits().to_be_bytes().to_vec()),
        (Value::Float8(value), Type::Float8) => Some(value.bits().to_be_bytes().to_vec()),
        (Value::Bytes(value), Type::Bytea) => Some(value.clone()),
        (Value::Inet(value), Type::Inet) => Some(value.binary()),
        (Value::Array(value), Type::Array(_) | Type::AnyArray) => Some(sql::array::encode(value)?),
        (Value::Json(value), Type::Json) => Some(value.as_bytes().to_vec()),
        (Value::Jsonb(value), Type::Jsonb) => {
            let mut bytes = vec![1];
            bytes.extend_from_slice(sql::jsonb::output(value).as_bytes());
            Some(bytes)
        }
        (Value::Date(value), Type::Date) => Some(value.to_be_bytes().to_vec()),
        (Value::Timetz(value), Type::Timetz(_)) => {
            let mut bytes = value.micros.to_be_bytes().to_vec();
            bytes.extend_from_slice(&(-value.east).to_be_bytes());
            Some(bytes)
        }
        (Value::Timestamp(value), Type::Timestamp(_)) => {
            if !sql::timestamp::valid(*value) {
                return Err(SqlError::new("XX000", "invalid timestamp result"));
            }
            Some(value.to_be_bytes().to_vec())
        }
        (Value::Timestamptz(value), Type::Timestamptz(_)) => {
            if !sql::timestamptz::valid(*value) {
                return Err(SqlError::new("XX000", "invalid timestamptz result"));
            }
            Some(value.to_be_bytes().to_vec())
        }
        (Value::Integer(value), Type::Oid) => Some(
            u32::try_from(*value)
                .map_err(|_| SqlError::new("XX000", "invalid oid result"))?
                .to_be_bytes()
                .to_vec(),
        ),
        (
            Value::Text(value),
            Type::Text | Type::Varchar(_) | Type::Name | Type::Cstring | Type::Void,
        ) => Some(value.as_bytes().to_vec()),
        _ => return Err(SqlError::new("XX000", "result type does not match value")),
    })
}

#[cfg(test)]
mod jsonb_tests {
    use super::*;

    #[test]
    fn jsonb_binary_carries_version_and_canonical_utf8() {
        assert_eq!(type_oid(3802).unwrap(), Type::Jsonb);
        let value = decode(b"\x01{\"bb\":1,\"a\":2}", Type::Jsonb, 1).unwrap();
        let context = sql::EvaluationContext::default();
        assert_eq!(
            encode(&value, Type::Jsonb, 1, context).unwrap(),
            Some(b"\x01{\"a\": 2, \"bb\": 1}".to_vec())
        );
        assert_eq!(
            encode(&value, Type::Jsonb, 0, context).unwrap(),
            Some(b"{\"a\": 2, \"bb\": 1}".to_vec())
        );
        assert_eq!(encode(&Value::Null, Type::Jsonb, 1, context).unwrap(), None);
    }

    #[test]
    fn jsonb_binary_rejects_bad_version_truncation_and_encoding() {
        assert_eq!(decode(b"", Type::Jsonb, 1).unwrap_err().code, "08P01");
        for version in [0, 2, 255] {
            assert_eq!(
                decode(&[version, b'{', b'}'], Type::Jsonb, 1)
                    .unwrap_err()
                    .code,
                "XX000"
            );
        }
        assert_eq!(
            decode(b"\x01\xff", Type::Jsonb, 1).unwrap_err().code,
            "22021"
        );
        assert_eq!(decode(b"\x01", Type::Jsonb, 1).unwrap_err().code, "22P02");
    }
}

struct StoredStatement {
    plan: PreparedStatement,
    columns: Arc<[Column]>,
    source_bytes: usize,
    source: Arc<str>,
    legacy_strings: bool,
    search_path: sql::SearchPath,
}

struct Portal {
    statement: Option<Arc<StoredStatement>>,
    columns: Arc<[Column]>,
    snapshot: Option<sql::SelectSnapshot>,
    values: Vec<Value>,
    formats: Vec<i16>,
    completed: Option<String>,
    returns_rows: bool,
}

#[derive(Default)]
pub(super) struct State {
    statements: BTreeMap<String, Arc<StoredStatement>>,
    portals: BTreeMap<String, Portal>,
    pub discard: bool,
}

pub(super) enum Reply {
    Complete(u8),
    Description {
        returns_rows: bool,
        parameters: Option<Vec<Type>>,
        columns: Vec<Column>,
        formats: Vec<i16>,
    },
    Executed(Box<Execution>),
    Nothing,
}

pub(super) struct Execution {
    pub output: sql::Output,
    pub formats: Vec<i16>,
    pub notice: Option<SqlError>,
    pub failure: Option<SqlError>,
}

impl State {
    pub fn clear_portal(&mut self) {
        self.portals.clear();
    }
    pub fn simple_query(&mut self) {
        self.statements.remove("");
        self.portals.remove("");
    }
    pub fn reap(&mut self, session: &mut sql::Session) {
        if session.take_transaction_ended() {
            self.end_transaction(session.status());
        }
    }
    fn end_transaction(&mut self, status: u8) {
        if status == b'E' {
            // Failed blocks retain portal identity and description, not executable resources.
            for portal in self.portals.values_mut() {
                portal.statement = None;
                portal.values.clear();
                portal.snapshot = None;
                portal.completed = None;
            }
        } else {
            self.portals.clear();
        }
    }
    fn retained_source_bytes(&self) -> usize {
        let mut seen = BTreeSet::new();
        self.statements
            .values()
            .chain(self.portals.values().filter_map(|p| p.statement.as_ref()))
            .filter(|plan| seen.insert(Arc::as_ptr(plan) as usize))
            .map(|plan| plan.source_bytes)
            .sum()
    }
    async fn refresh_statement(
        &mut self,
        name: &str,
        session: &mut sql::Session,
    ) -> Result<Arc<StoredStatement>> {
        let old = self.statements.get(name).cloned().ok_or_else(|| {
            SqlError::new(
                "26000",
                format!("prepared statement \"{name}\" does not exist"),
            )
        })?;
        let search_path = session.evaluation_context().search_path;
        // An unqualified prepared target may now be shadowed by a session table.
        // Source DDL can also change a VALUES expression's assignment type
        // while leaving the INSERT target descriptor unchanged.
        if old.search_path == search_path
            && !session.has_temporary_tables()
            && !old.plan.has_insert_subqueries()
        {
            return Ok(old);
        }
        let plan = session
            .prepare_in_mode(&old.source, old.plan.parameter_types(), old.legacy_strings)
            .await?;
        let columns = plan.describe();
        if plan.parameter_types() != old.plan.parameter_types()
            || columns.len() != old.columns.len()
            || columns
                .iter()
                .zip(old.columns.iter())
                .any(|(a, b)| a.name != b.name || a.ty != b.ty || a.qualifier != b.qualifier)
        {
            return Err(SqlError::new(
                "0A000",
                "cached plan must not change result type",
            ));
        }
        let retained_by_portal = self.portals.values().any(|p| {
            p.statement
                .as_ref()
                .is_some_and(|stored| Arc::ptr_eq(stored, &old))
        });
        let released = if retained_by_portal {
            0
        } else {
            old.source_bytes
        };
        if self.retained_source_bytes() - released + old.source_bytes > 4 * 1024 * 1024 {
            return Err(SqlError::new("54000", "retained statement limit exceeded"));
        }
        let replacement = Arc::new(StoredStatement {
            plan,
            columns: columns.into(),
            source_bytes: old.source_bytes,
            source: old.source.clone(),
            legacy_strings: old.legacy_strings,
            search_path,
        });
        self.statements.insert(name.to_owned(), replacement.clone());
        Ok(replacement)
    }
    pub fn fail(&mut self, session: &mut sql::Session) {
        session.extended_error();
        self.end_transaction(session.status());
        self.discard = true;
    }
    pub async fn handle(
        &mut self,
        tag: u8,
        data: &[u8],
        session: &mut sql::Session,
    ) -> Result<Reply> {
        if matches!(tag, b'P' | b'B' | b'D' | b'E') {
            session.check_statement_timeout()?;
        }
        let mut reader = Reader(data);
        match tag {
            b'P' => {
                let name = reader.string()?;
                name_limit(name)?;
                if name.is_empty() {
                    self.statements.remove(name);
                } else if self.statements.contains_key(name) {
                    return Err(SqlError::new(
                        "42P05",
                        format!("prepared statement \"{name}\" already exists"),
                    ));
                }
                let query = reader.string()?;
                let count = reader.u16()?;
                if count > MAX_PARAMETERS {
                    return Err(SqlError::new("54000", "parameter count limit exceeded"));
                }
                let mut types = Vec::with_capacity(count);
                let registry = if count > 0 {
                    session.enum_registry().await?
                } else {
                    Default::default()
                };
                for _ in 0..count {
                    let oid = reader.i32()?;
                    types.push(if registry.hstore_oid() == Some(oid as u32) {
                        Type::Hstore(oid as u32)
                    } else if registry.vector.type_oid(sql::vector_catalog::Kind::Half)
                        == Some(oid as u32)
                    {
                        Type::Halfvec(sql::halfvec_type::HalfvecType {
                            oid: oid as u32,
                            dimensions: None,
                        })
                    } else if registry
                        .vector
                        .installation()
                        .is_some_and(|i| i.vector_oid == oid as u32)
                    {
                        Type::Vector(sql::vector_type::VectorType {
                            oid: oid as u32,
                            dimensions: None,
                        })
                    } else if let Some(domain) = registry.domain(oid as u32) {
                        Type::Domain(domain)
                    } else if let Some(kind) = registry.range(oid as u32) {
                        Type::Range(kind)
                    } else if let Some(kind) = registry.multirange(oid as u32) {
                        Type::MultiRange(kind)
                    } else if let Some(element) = registry.enum_array(oid as u32) {
                        Type::Array(element)
                    } else if registry.definition(oid as u32).is_some() {
                        Type::Enum(oid as u32)
                    } else {
                        type_oid(oid)?
                    });
                }

                reader.finish()?;
                let source_bytes = query.len() + types.len() * 4;
                if self.statements.len() >= 64
                    || self.retained_source_bytes() + source_bytes > 4 * 1024 * 1024
                {
                    return Err(SqlError::new("54000", "retained statement limit exceeded"));
                }
                let plan = session.prepare_statement(query, &types).await?;
                let source_bytes = query.len() + plan.parameter_types().len() * 4;
                if self.retained_source_bytes() + source_bytes > 4 * 1024 * 1024 {
                    return Err(SqlError::new("54000", "retained statement limit exceeded"));
                }
                let columns = plan.describe().into();
                self.statements.insert(
                    name.to_owned(),
                    Arc::new(StoredStatement {
                        plan,
                        columns,
                        source_bytes,
                        source: Arc::from(query),
                        legacy_strings: session.legacy_strings(),
                        search_path: session.evaluation_context().search_path,
                    }),
                );
                Ok(Reply::Complete(b'1'))
            }
            b'B' => {
                let portal_name = reader.string()?;
                let statement_name = reader.string()?;
                name_limit(portal_name)?;
                name_limit(statement_name)?;
                let stored = self
                    .statements
                    .get(statement_name)
                    .cloned()
                    .ok_or_else(|| {
                        SqlError::new(
                            "26000",
                            format!("prepared statement \"{statement_name}\" does not exist"),
                        )
                    })?;
                let statement = &stored.plan;
                if !statement.is_transaction_exit() {
                    session.start_extended_command().await?;
                }
                if portal_name.is_empty() {
                    self.portals.remove(portal_name);
                } else if self.portals.contains_key(portal_name) {
                    return Err(SqlError::new(
                        "42P03",
                        format!("cursor \"{portal_name}\" already exists"),
                    ));
                }
                if self.portals.len() >= 64 {
                    return Err(SqlError::new("54000", "retained portal limit exceeded"));
                }
                let formats = reader.formats(true)?;
                let count = reader.u16()?;
                if count != statement.parameter_types().len() {
                    let required = statement.parameter_types().len();
                    return Err(SqlError::new(
                        "08P01",
                        format!(
                            "bind message supplies {count} parameters, but prepared statement \"{statement_name}\" requires {required}"
                        ),
                    ));
                }
                let formats = expand_formats(&formats, count)?;
                let relations = if statement.parameter_types().iter().any(|ty| {
                    matches!(
                        ty,
                        Type::Regclass
                            | Type::Registered(_)
                            | Type::Regnamespace
                            | Type::Regtype
                            | Type::Enum(_)
                            | Type::Array(sql::array::Element::Enum(..))
                            | Type::Hstore(_)
                            | Type::Vector(_)
                            | Type::Halfvec(_)
                    )
                }) {
                    session.relation_names().await?
                } else {
                    Default::default()
                };
                let mut values = Vec::with_capacity(count);
                for (ty, format) in statement.parameter_types().iter().zip(formats) {
                    if matches!(ty, Type::AnyRange | Type::AnyEnum | Type::AnyElement)
                        && format == 1
                    {
                        return Err(SqlError::new(
                            "42883",
                            format!("no binary input function available for type {}", ty.name()),
                        ));
                    }
                    let length = reader.i32()?;
                    values.push(if length == -1 {
                        Value::Null
                    } else {
                        if length < 0 {
                            return Err(malformed("invalid parameter length"));
                        }
                        decode_with_relations(
                            reader.bytes(length as usize)?,
                            *ty,
                            format,
                            Some(&relations),
                            session.evaluation_context(),
                        )
                        .map_err(|mut error| {
                            if matches!(
                                *ty,
                                sql::tid::TYPE | Type::Uuid | Type::Halfvec(_) | Type::Vector(_)
                            ) && format == 1
                                && error.code == "22P03"
                            {
                                error.message = format!(
                                    "incorrect binary data format in bind parameter {}",
                                    values.len() + 1
                                );
                            }
                            error
                        })?
                    });
                }
                let formats = expand_formats(&reader.formats(false)?, statement.describe().len())?;
                reader.finish()?;
                statement.validate_parameters(&values)?;
                let retained: usize = self
                    .portals
                    .values()
                    .flat_map(|p| &p.values)
                    .map(Value::bytes)
                    .sum();
                if retained + values.iter().map(Value::bytes).sum::<usize>() > 8 * 1024 * 1024 {
                    return Err(SqlError::new(
                        "54000",
                        "retained parameter payload limit exceeded",
                    ));
                }
                let stored = self.refresh_statement(statement_name, session).await?;
                let statement = &stored.plan;
                if !statement.is_transaction_exit() {
                    session.revalidate_statement(statement).await?;
                }
                let retained_snapshots: usize = self
                    .portals
                    .values()
                    .filter_map(|p| p.snapshot.as_ref())
                    .map(sql::SelectSnapshot::payload_bytes)
                    .sum();
                let snapshot = session
                    .bind_snapshot(
                        statement,
                        (64 * 1024 * 1024_usize).saturating_sub(retained_snapshots),
                    )
                    .await?;
                self.portals.insert(
                    portal_name.to_owned(),
                    Portal {
                        columns: stored.columns.clone(),
                        snapshot,
                        statement: Some(stored.clone()),
                        values,
                        formats,
                        completed: None,
                        returns_rows: statement.returns_rows(),
                    },
                );
                Ok(Reply::Complete(b'2'))
            }
            b'D' => {
                let kind = reader.byte()?;
                let name = reader.string()?;
                name_limit(name)?;
                reader.finish()?;
                match kind {
                    b'S' => {
                        let stored = self.statements.get(name).cloned().ok_or_else(|| {
                            SqlError::new(
                                "26000",
                                format!("prepared statement \"{name}\" does not exist"),
                            )
                        })?;
                        let stored = if session.status() != b'E' || stored.plan.returns_rows() {
                            // Describe without a result tuple does not request a new plan.
                            let refreshed = if !stored.plan.returns_rows() {
                                stored
                            } else {
                                self.refresh_statement(name, session).await?
                            };
                            session.revalidate_statement(&refreshed.plan).await?;
                            refreshed
                        } else {
                            stored
                        };
                        let statement = &stored.plan;
                        let columns = statement.describe();
                        Ok(Reply::Description {
                            returns_rows: statement.returns_rows(),
                            parameters: Some(statement.parameter_types().to_vec()),
                            formats: vec![0; columns.len()],
                            columns,
                        })
                    }
                    b'P' => {
                        let portal = self.portals.get(name).ok_or_else(|| {
                            SqlError::new("34000", format!("portal \"{name}\" does not exist"))
                        })?;
                        if session.status() != b'E' || portal.returns_rows {
                            session.start_extended_command().await?;
                        }
                        Ok(Reply::Description {
                            returns_rows: portal.returns_rows,
                            parameters: None,
                            columns: portal.columns.to_vec(),
                            formats: portal.formats.clone(),
                        })
                    }
                    _ => Err(malformed("invalid Describe target")),
                }
            }
            b'E' => {
                let name = reader.string()?;
                name_limit(name)?;
                let max_rows = reader.i32()?;
                reader.finish()?;
                if max_rows != 0 {
                    return Err(SqlError::new(
                        "0A000",
                        "portal suspension is not supported yet",
                    ));
                }
                let portal = self.portals.get_mut(name).ok_or_else(|| {
                    SqlError::new("34000", format!("portal \"{name}\" does not exist"))
                })?;
                if session.status() == b'E'
                    && portal
                        .statement
                        .as_ref()
                        .is_none_or(|s| !s.plan.is_transaction_exit())
                {
                    session.start_extended_command().await?;
                }
                let statement = portal
                    .statement
                    .as_ref()
                    .ok_or_else(|| SqlError::new("55000", "portal cannot be run"))?;
                if let Some(tag) = &portal.completed {
                    if !tag.is_empty() && !tag.starts_with("SELECT ") {
                        return Err(SqlError::new("55000", "portal cannot be run"));
                    }
                    return Ok(Reply::Executed(Box::new(Execution {
                        output: sql::Output {
                            is_query: true,
                            relations: Default::default(),
                            columns: vec![],
                            rows: vec![],
                            tag: tag.clone(),
                        },
                        formats: vec![],
                        notice: None,
                        failure: None,
                    })));
                }
                let (output, notice, failure) = session
                    .execute_bound_partial(
                        &statement.plan,
                        &portal.values,
                        portal.snapshot.as_ref(),
                        Some(name),
                    )
                    .await?;
                if !output.rows.is_empty()
                    && portal.formats.iter().any(|format| ![0, 1].contains(format))
                {
                    return Err(SqlError::new("22023", "unsupported result format code"));
                }
                for (index, (column, format)) in
                    output.columns.iter().zip(&portal.formats).enumerate()
                {
                    if *format != 1
                        || output.rows.is_empty()
                        || matches!(
                            column.ty,
                            sql::tid::TYPE
                                | sql::jsonpath::TYPE
                                | sql::txid::XID
                                | sql::txid::XID8
                                | sql::txid::PG_SNAPSHOT
                        )
                    {
                        continue;
                    }
                    if matches!(column.ty, Type::Domain(_) | Type::Scalar(_) | Type::Array(sql::array::Element::Scalar(_) | sql::array::Element::Domain(_)))
                        || (column.ty == Type::AnyArray && output.rows.iter().any(|row| matches!(&row[index], Value::Array(a) if matches!(a.element, sql::array::Element::Scalar(_) | sql::array::Element::Domain(_))))) {
                        return Err(SqlError::new("0A000","binary result format is unsupported for this type"));
                    }
                }
                if !output.rows.is_empty()
                    && output
                        .columns
                        .iter()
                        .zip(&portal.formats)
                        .any(|(column, format)| {
                            matches!(column.ty, Type::AnyRange | Type::AnyEnum | Type::AnyElement)
                                && *format == 1
                        })
                {
                    return Err(SqlError::new(
                        "42883",
                        format!(
                            "no binary output function available for type {}",
                            output
                                .columns
                                .iter()
                                .zip(&portal.formats)
                                .find(|(c, f)| matches!(
                                    c.ty,
                                    Type::AnyRange | Type::AnyEnum | Type::AnyElement
                                ) && **f == 1)
                                .expect("checked output")
                                .0
                                .ty
                                .name()
                        ),
                    ));
                }
                portal.completed = Some(if output.tag.starts_with("SELECT ") {
                    "SELECT 0".into()
                } else {
                    output.tag.clone()
                });
                Ok(Reply::Executed(Box::new(Execution {
                    output,
                    formats: portal.formats.clone(),
                    notice,
                    failure: {
                        if failure.is_some() {
                            self.discard = true;
                        }
                        failure
                    },
                })))
            }
            b'C' => {
                let kind = reader.byte()?;
                let name = reader.string()?;
                name_limit(name)?;
                reader.finish()?;
                match kind {
                    b'S' => {
                        self.statements.remove(name);
                    }
                    b'P' => {
                        self.portals.remove(name);
                    }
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

#[cfg(test)]
mod resolution_tests {
    use super::*;

    #[test]
    fn bound_enum_oid_remains_valid_and_errors_use_qualified_type_name() {
        let mut names = sql::regclass::RelationNames::default();
        names
            .enums
            .insert(16384, "wire.mood".into(), vec!["quiet".into()])
            .unwrap();
        let context = sql::EvaluationContext {
            search_path: sql::SearchPath::Empty,
            ..Default::default()
        };
        for format in [0, 1] {
            let value =
                decode_with_relations(b"quiet", Type::Enum(16384), format, Some(&names), context)
                    .unwrap();
            assert!(
                matches!(value, Value::Enum(value) if value.oid == 16384 && value.label == "quiet")
            );
            let error =
                decode_with_relations(b"bad", Type::Enum(16384), format, Some(&names), context)
                    .unwrap_err();
            assert_eq!(error.code, "22P02");
            assert_eq!(
                error.message,
                "invalid input value for enum public.\"wire.mood\": \"bad\""
            );
        }
    }

    #[test]
    fn regclass_text_parameters_use_session_resolution_context() {
        let names = sql::regclass::RelationNames {
            names: BTreeMap::from([("wire_target".into(), 16384)]),
            ..Default::default()
        };
        let context = sql::EvaluationContext {
            search_path: sql::SearchPath::Empty,
            ..Default::default()
        };
        assert_eq!(
            decode_with_relations(b"wire_target", Type::Regclass, 0, Some(&names), context)
                .unwrap_err()
                .code,
            "42P01"
        );
        for input in [b"public.wire_target".as_slice(), b"16384"] {
            assert_eq!(
                decode_with_relations(input, Type::Regclass, 0, Some(&names), context).unwrap(),
                Value::Relation(16384)
            );
        }
        assert_eq!(
            decode_with_relations(
                &16384_u32.to_be_bytes(),
                Type::Regclass,
                1,
                Some(&names),
                context
            )
            .unwrap(),
            Value::Relation(16384)
        );
        assert_eq!(
            decode_with_relations(
                b"wire_target",
                Type::Regclass,
                0,
                Some(&names),
                sql::EvaluationContext::default()
            )
            .unwrap(),
            Value::Relation(16384)
        );
    }
    #[test]
    fn vector_wire_values_require_identity_and_preserve_signed_zero() {
        let mut names = sql::regclass::RelationNames::default();
        names.enums.vector = sql::vector_catalog::State::Installed(
            sql::vector_catalog::Installation::new(&[16384, 16385, 16386, 16387, 16388]).unwrap(),
        );
        let context = sql::EvaluationContext::default().with_relations(&names);
        let identity = sql::vector_type::VectorType {
            oid: 16385,
            dimensions: Some(2),
        };
        let ty = Type::Vector(identity);
        let value = sql::vector::input("[0,-0]").unwrap();
        for (format, bytes) in [(0, value.output().into_bytes()), (1, value.encode())] {
            let decoded = decode_with_relations(&bytes, ty, format, Some(&names), context).unwrap();
            assert_eq!(
                encode(&decoded, ty, format, context).unwrap(),
                Some(bytes.clone())
            );
            assert_eq!(
                decode_with_relations(&bytes, ty, format, None, context)
                    .unwrap_err()
                    .code,
                "42704"
            );
            let missing = Type::Vector(sql::vector_type::VectorType {
                oid: 16399,
                ..identity
            });
            assert_eq!(
                decode_with_relations(&bytes, missing, format, Some(&names), context)
                    .unwrap_err()
                    .code,
                "42704"
            );
            let wrong_dimension = Type::Vector(identity.with_dimensions(Some(3)));
            assert_eq!(
                decode_with_relations(&bytes, wrong_dimension, format, Some(&names), context)
                    .unwrap_err()
                    .code,
                "22000"
            );
        }
    }

    #[test]
    fn hstore_wire_values_require_the_registered_identity() {
        let mut names = sql::regclass::RelationNames::default();
        names.enums.hstore = Some(
            sql::extensions::HstoreInstallation::new(
                &(16384..16384 + sql::extensions::HSTORE_FUNCTIONS.len() as u32 + 2)
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        );
        let context = sql::EvaluationContext::default().with_relations(&names);
        let value = sql::hstore::input("a=>1,b=>NULL").unwrap();
        for (format, bytes) in [(0, value.output().into_bytes()), (1, value.encode())] {
            let decoded =
                decode_with_relations(&bytes, Type::Hstore(16385), format, Some(&names), context)
                    .unwrap();
            assert_eq!(decoded, Value::Hstore(16385, value.clone()));
            assert_eq!(
                encode(&decoded, Type::Hstore(16385), format, context).unwrap(),
                Some(bytes.clone())
            );
            assert_eq!(
                decode_with_relations(&bytes, Type::Hstore(16386), format, Some(&names), context)
                    .unwrap_err()
                    .code,
                "42704"
            );
            assert_eq!(
                decode_with_relations(&bytes, Type::Hstore(16385), format, None, context)
                    .unwrap_err()
                    .code,
                "42704"
            );
        }
    }
}
