#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Function {
    Now = 1299,
    CharLength = 1381,
    TextLeft = 3060,
    GenRandomUuid = 3432,
    UuidV4 = 6428,
    NumericIn = 1701,
    TsVectorIn = 3610,
    UuidIn = 2952,
    ArrayIn = 750,
    RangeIn = 3834,
    AnyRangeIn = 3832,
    EnumIn = 3506,
    AnyEnumIn = 3504,
    AnyArrayIn = 2296,
    BoolIn = 1242,
    ByteaIn = 1244,
    CharIn = 1245,
    NameIn = 34,
    Int2In = 38,
    Int4In = 42,
    RegprocIn = 44,
    RegclassIn = 2218,
    TextIn = 46,
    Int8In = 460,
    Float4In = 200,
    Float8In = 214,
    OidIn = 1798,
    CstringIn = 2292,
    VarcharIn = 1046,
    TimestampIn = 1312,
    TimestamptzIn = 1150,
    DateIn = 1084,
    InetIn = 910,
    JsonIn = 321,
    JsonbIn = 3806,
    BoolEq = 60,
    BoolNe = 84,
    InputIsValid = 6210,
    InputErrorInfo = 6211,
}

// Only executable functions belong here. PostgreSQL's pg_proc.dat supplies
// stable identities, not permission to advertise unimplemented functions.
const FUNCTIONS: &[(&str, Function)] = &[
    ("now", Function::Now),
    ("char_length", Function::CharLength),
    ("left", Function::TextLeft),
    ("gen_random_uuid", Function::GenRandomUuid),
    ("uuidv4", Function::UuidV4),
    ("numeric_in", Function::NumericIn),
    ("tsvectorin", Function::TsVectorIn),
    ("uuid_in", Function::UuidIn),
    ("array_in", Function::ArrayIn),
    ("range_in", Function::RangeIn),
    ("anyrange_in", Function::AnyRangeIn),
    ("enum_in", Function::EnumIn),
    ("anyenum_in", Function::AnyEnumIn),
    ("anyarray_in", Function::AnyArrayIn),
    ("boolin", Function::BoolIn),
    ("byteain", Function::ByteaIn),
    ("charin", Function::CharIn),
    ("namein", Function::NameIn),
    ("int2in", Function::Int2In),
    ("int4in", Function::Int4In),
    ("regprocin", Function::RegprocIn),
    ("regclassin", Function::RegclassIn),
    ("textin", Function::TextIn),
    ("int8in", Function::Int8In),
    ("float4in", Function::Float4In),
    ("float8in", Function::Float8In),
    ("oidin", Function::OidIn),
    ("cstring_in", Function::CstringIn),
    ("varcharin", Function::VarcharIn),
    ("timestamp_in", Function::TimestampIn),
    ("timestamptz_in", Function::TimestamptzIn),
    ("date_in", Function::DateIn),
    ("inet_in", Function::InetIn),
    ("json_in", Function::JsonIn),
    ("jsonb_in", Function::JsonbIn),
    ("booleq", Function::BoolEq),
    ("boolne", Function::BoolNe),
    ("pg_input_is_valid", Function::InputIsValid),
    ("pg_input_error_info", Function::InputErrorInfo),
];

impl Function {
    pub fn input_type(self) -> Option<super::types::Type> {
        use super::types::Type;
        Some(match self {
            Self::AnyArrayIn => Type::AnyArray,
            Self::AnyRangeIn => Type::AnyRange,
            Self::AnyEnumIn => Type::AnyEnum,
            Self::RangeIn => Type::Int4Range,
            Self::BoolIn => Type::Bool,
            Self::ByteaIn => Type::Bytea,
            Self::CharIn => Type::Char,
            Self::NameIn => Type::Name,
            Self::Int2In => Type::Int2,
            Self::Int4In => Type::Int4,
            Self::RegprocIn => Type::Regproc,
            Self::RegclassIn => Type::Regclass,
            Self::TextIn => Type::Text,
            Self::Int8In => Type::Int8,
            Self::Float4In => Type::Float4,
            Self::Float8In => Type::Float8,
            Self::NumericIn => Type::Numeric,
            Self::TsVectorIn => Type::TsVector,
            Self::UuidIn => Type::Uuid,
            Self::OidIn => Type::Oid,
            Self::CstringIn => Type::Cstring,
            Self::VarcharIn => Type::Varchar(None),
            Self::TimestampIn => Type::Timestamp(None),
            Self::TimestamptzIn => Type::Timestamptz(None),
            Self::DateIn => Type::Date,
            Self::InetIn => Type::Inet,
            Self::JsonIn => Type::Json,
            Self::JsonbIn => Type::Jsonb,
            _ => return None,
        })
    }
}

pub fn input_functions() -> impl Iterator<Item = (super::types::Type, Function)> {
    FUNCTIONS
        .iter()
        .filter_map(|(_, function)| function.input_type().map(|ty| (ty, *function)))
        .chain(
            [
                super::array::Element::Int4,
                super::array::Element::Int8,
                super::array::Element::Text,
                super::array::Element::Varchar(None),
                super::array::Element::Inet,
            ]
            .into_iter()
            .map(|element| (super::types::Type::Array(element), Function::ArrayIn)),
        )
}

pub fn named(name: &str) -> Option<Function> {
    FUNCTIONS
        .iter()
        .find_map(|(candidate, function)| (*candidate == name).then_some(*function))
}

pub fn name_for_oid(oid: u32) -> Option<&'static str> {
    FUNCTIONS
        .iter()
        .find_map(|(name, function)| (*function as u32 == oid).then_some(*name))
}

pub(super) fn text_left(mut text: String, count: i32) -> String {
    let end = if count < 0 {
        text.char_indices()
            .rev()
            .nth(count.unsigned_abs() as usize - 1)
            .map_or(0, |(offset, _)| offset)
    } else {
        text.char_indices()
            .nth(count as usize)
            .map_or(text.len(), |(offset, _)| offset)
    };
    if end < text.len() {
        text.truncate(end);
        // Retained text is charged by length, including in projected index keys.
        text.shrink_to_fit();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, Value, run};

    #[test]
    fn inventory_functions_execute_and_keep_distinct_identities() {
        let mut catalog = Catalog::default();
        for (index, (name, function)) in FUNCTIONS.iter().enumerate() {
            assert!(FUNCTIONS[..index].iter().all(|(prior_name, prior)| {
                name != prior_name && *function as u32 != *prior as u32
            }));
            if matches!(function, Function::GenRandomUuid | Function::UuidV4) {
                let result = run(&format!("SELECT {name}()"), &mut catalog).unwrap();
                assert!(
                    matches!(result.rows.as_slice(),[row] if matches!(row.as_slice(),[Value::Uuid(_)]))
                );
                continue;
            }
            if *function == Function::Now {
                assert_eq!(
                    run("SELECT now()", &mut catalog).err().unwrap().code,
                    "XX000"
                );
                continue;
            }
            let sql = match function {
                Function::CharLength => format!("SELECT {name}('aé雪')"),
                Function::TextLeft => format!("SELECT {name}('aé雪', -1)"),
                Function::EnumIn => format!("SELECT {name}(NULL,0)"),
                Function::BoolEq | Function::BoolNe => format!("SELECT {name}(true, false)"),
                Function::InputIsValid => format!("SELECT {name}('true', 'bool')"),
                Function::InputErrorInfo => format!("SELECT * FROM {name}('true', 'bool')"),
                Function::NumericIn
                | Function::ArrayIn
                | Function::RangeIn
                | Function::AnyRangeIn
                | Function::VarcharIn
                | Function::TimestampIn
                | Function::TimestamptzIn => {
                    format!("SELECT {name}(NULL, 0, -1)")
                }
                _ => format!("SELECT {name}(NULL)"),
            };
            let expected = match function {
                Function::CharLength => vec![Value::Integer(3)],
                Function::TextLeft => vec![Value::Text("aé".into())],
                Function::BoolEq => vec![Value::Bool(false)],
                Function::BoolNe | Function::InputIsValid => vec![Value::Bool(true)],
                Function::InputErrorInfo => vec![Value::Null; 4],
                _ => vec![Value::Null],
            };
            assert_eq!(run(&sql, &mut catalog).unwrap().rows, vec![expected]);
        }
    }

    #[test]
    fn left_counts_unicode_scalars_at_both_ends() {
        for (count, expected) in [
            (i32::MIN, ""),
            (-4, ""),
            (-3, "a"),
            (-1, "aé雪"),
            (0, ""),
            (2, "aé"),
            (4, "aé雪𐐀"),
            (i32::MAX, "aé雪𐐀"),
        ] {
            assert_eq!(text_left("aé雪𐐀".into(), count), expected);
        }
    }

    #[test]
    fn unsupported_functions_and_wrong_call_contexts_fail() {
        let mut catalog = Catalog::default();
        for sql in [
            "SELECT version()",
            "SELECT boolout(true)",
            "SELECT booleq(true)",
            "SELECT pg_input_error_info('true', 'bool')",
            "SELECT * FROM booleq(true, false)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42883", "{sql}");
        }
    }
}
