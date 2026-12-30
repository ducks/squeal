use super::super::parser::{IndexClass, TextOrder};
use super::*;

impl TextOrder {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Bpchar => "bpchar_ops",
            Self::Varchar => "varchar_ops",
            Self::TextPattern => "text_pattern_ops",
            Self::VarcharPattern => "varchar_pattern_ops",
        }
    }
}

// pg_opclass and pg_opfamily identities from PostgreSQL 18.7.
struct Class {
    name: &'static str,
    oid: i64,
    input: i32,
    family: i64,
    family_name: &'static str,
    alternate: Option<TextOrder>,
}

const fn class(
    name: &'static str,
    oid: i64,
    input: i32,
    family: i64,
    family_name: &'static str,
    alternate: Option<TextOrder>,
) -> Class {
    Class {
        name,
        oid,
        input,
        family,
        family_name,
        alternate,
    }
}

const CLASSES: &[Class] = &[
    class("bool_ops", 10003, 16, 424, "bool_ops", None),
    class(
        "bpchar_ops",
        10004,
        1042,
        426,
        "bpchar_ops",
        Some(TextOrder::Bpchar),
    ),
    class("date_ops", 3122, 1082, 434, "datetime_ops", None),
    class("float4_ops", 10012, 700, 1970, "float_ops", None),
    class("float8_ops", 3123, 701, 1970, "float_ops", None),
    class("inet_ops", 10015, 869, 1974, "network_ops", None),
    class("int2_ops", 1979, 21, 1976, "integer_ops", None),
    class("int4_ops", 1978, 23, 1976, "integer_ops", None),
    class("int8_ops", 3124, 20, 1976, "integer_ops", None),
    class("macaddr8_ops", 10026, 774, 3371, "macaddr8_ops", None),
    class("macaddr_ops", 10024, 829, 1984, "macaddr_ops", None),
    class("name_ops", 10028, 19, 1994, "text_ops", None),
    class("oid_ops", 1981, 26, 1989, "oid_ops", None),
    class("range_ops", 10076, 3831, 3901, "range_ops", None),
    class("multirange_ops", 10080, 4537, 4199, "multirange_ops", None),
    class("text_ops", 3126, 25, 1994, "text_ops", None),
    class(
        "text_pattern_ops",
        4217,
        25,
        2095,
        "text_pattern_ops",
        Some(TextOrder::TextPattern),
    ),
    class("tid_ops", 10050, 27, 2789, "tid_ops", None),
    class("timestamp_ops", 3128, 1114, 434, "datetime_ops", None),
    class("timestamptz_ops", 3127, 1184, 434, "datetime_ops", None),
    class(
        "varchar_ops",
        10044,
        25,
        1994,
        "text_ops",
        Some(TextOrder::Varchar),
    ),
    class(
        "varchar_pattern_ops",
        4218,
        25,
        2095,
        "text_pattern_ops",
        Some(TextOrder::VarcharPattern),
    ),
];

pub(super) fn resolve(catalog: &Catalog, spec: &IndexClass, ty: Type) -> Result<Option<TextOrder>> {
    let name = &spec.name;
    if let Some(schema) = &name.schema {
        if !name.catalog_visible() && catalog.namespaces.oid(schema).is_none() {
            return Err(SqlError::new(
                "3F000",
                format!("schema \"{schema}\" does not exist"),
            ));
        }
    }
    let class = CLASSES
        .iter()
        .find(|c| name.catalog_visible() && c.name == name.name)
        .ok_or_else(|| {
            SqlError::new(
                "42704",
                format!("operator class \"{name}\" does not exist for access method \"btree\""),
            )
        })?;
    if class.input != ty.oid()
        && !(class.input == 3831 && matches!(ty, Type::Range(_)) && crate::sql::ranges::btree(ty))
        && !(class.input == 4537 && ty == crate::sql::ranges::multirange::NUMERIC)
        && !(matches!(ty, Type::Text | Type::Varchar(_)) && matches!(class.input, 25 | 1042))
    {
        return Err(SqlError::new(
            "42804",
            format!(
                "operator class \"{name}\" does not accept data type {}",
                ty.display_name()
            ),
        ));
    }
    if spec.options {
        return Err(SqlError::new(
            "22023",
            format!("operator class {} has no options", class.name),
        ));
    }
    Ok(class.alternate)
}

pub(super) fn append(name: &str, rows: &mut Vec<Vec<Value>>) {
    use Value::{Integer as oid, Text};
    for (i, c) in CLASSES.iter().enumerate() {
        match name {
            "pg_opclass" => rows.push(vec![
                oid(c.oid),
                oid(403),
                Text(c.name.into()),
                oid(11),
                oid(c.family),
                oid(c.input.into()),
                Value::Bool(c.alternate.is_none() || c.alternate == Some(TextOrder::Bpchar)),
                oid(if c.input == 19 { 2275 } else { 0 }),
            ]),
            "pg_opfamily" if !CLASSES[..i].iter().any(|other| other.family == c.family) => rows
                .push(vec![
                    oid(c.family),
                    oid(403),
                    Text(c.family_name.into()),
                    oid(11),
                ]),
            _ => {}
        }
    }
}

pub(super) fn class_oid(input: i32, alternate: Option<TextOrder>) -> Option<i64> {
    let oid = match input {
        17 => 10006,
        18 => 10007,
        24 | 2205 | 2206 => 1981,
        30 => 10032,
        790 => 10047,
        1083 => 10038,
        1186 => 10022,
        1266 => 10041,
        1560 => 10002,
        1562 => 10043,
        1700 => 3125,
        2277 => 10000,
        2950 => 10065,
        3220 => 10067,
        3500 => 10069,
        3614 => 10071,
        3615 => 10074,
        3802 => 10088,
        3906 => 10076,
        4532 => 10080,
        _ => {
            return CLASSES
                .iter()
                .find(|c| {
                    if let Some(alt) = alternate {
                        c.alternate == Some(alt)
                    } else {
                        c.input == if input == 1043 { 25 } else { input }
                    }
                })
                .map(|c| c.oid);
        }
    };
    Some(oid)
}
