//! Typed restore and clear arguments for PostgreSQL 18.7 column statistics.
use super::{Notice, SqlError, Type, Value, array::Element, types::Result};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct Stats {
    pub(super) schema: String,
    pub(super) name: String,
    pub(super) attname: Option<String>,
    pub(super) attnum: Option<i16>,
    pub(super) inherited: Option<bool>,
    pub(super) values: BTreeMap<String, Value>,
    pub(super) success: bool,
}

impl Stats {
    // For restore, PostgreSQL checks inherited only after resolving the column.
    pub(super) fn require_inherited(&self) -> Result<bool> {
        self.inherited.ok_or_else(|| missing("inherited"))
    }
}

fn missing(key: &str) -> SqlError {
    SqlError::new("22023", format!("argument \"{key}\" must not be null"))
}

fn text(key: &str, value: Option<&Value>) -> Result<String> {
    match value {
        Some(Value::Text(name)) => Ok(name.clone()),
        Some(Value::Null) | None => Err(missing(key)),
        _ => Err(SqlError::new(
            "0A000",
            "unsupported statistics name representation",
        )),
    }
}

fn normalized(ty: Type) -> Type {
    match ty {
        Type::Unknown | Type::Collated(_) => Type::Text,
        _ => ty,
    }
}

fn expected(key: &str) -> Option<Type> {
    match key {
        "schemaname"
        | "relname"
        | "attname"
        | "most_common_vals"
        | "histogram_bounds"
        | "most_common_elems"
        | "range_length_histogram"
        | "range_bounds_histogram" => Some(Type::Text),
        "attnum" => Some(Type::Int2),
        "inherited" => Some(Type::Bool),
        "null_frac" | "n_distinct" | "correlation" | "range_empty_frac" => Some(Type::Float4),
        "avg_width" => Some(Type::Int4),
        "most_common_freqs" | "most_common_elem_freqs" | "elem_count_histogram" => {
            Some(Type::Array(Element::Float4))
        }
        _ => None,
    }
}

fn clear_args(args: &[(Type, Value)]) -> Result<Stats> {
    let invalid = || {
        let types = args
            .iter()
            .map(|(t, _)| t.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        SqlError::new(
            "42883",
            format!("function pg_clear_attribute_stats({types}) does not exist"),
        )
    };
    let [(a, schema), (b, name), (c, att), (d, flag)] = args else {
        return Err(invalid());
    };
    if [*a, *b, *c]
        .into_iter()
        .any(|t| normalized(t) != Type::Text)
        || !matches!(d, Type::Bool | Type::Unknown)
    {
        return Err(invalid());
    }
    let schema = text("schemaname", Some(schema))?;
    let name = text("relname", Some(name))?;
    let attname = Some(text("attname", Some(att))?);
    let inherited = Some(match flag {
        Value::Bool(b) => *b,
        Value::Text(s) if *d == Type::Unknown => super::types::boolean(s)?,
        Value::Null => return Err(missing("inherited")),
        _ => return Err(invalid()),
    });
    Ok(Stats {
        schema,
        name,
        attname,
        attnum: None,
        inherited,
        values: BTreeMap::new(),
        success: true,
    })
}

pub(super) fn parse(
    clear: bool,
    args: &[(Type, Value)],
    notices: &mut Vec<Notice>,
) -> Result<Stats> {
    if clear {
        return clear_args(args);
    }
    if args.is_empty() {
        return Err(SqlError::new(
            "42883",
            "function pg_restore_attribute_stats() does not exist",
        ));
    }
    let pairs = args.chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return Err(
            SqlError::new("XX000", "variadic arguments must be name/value pairs").hint(
                "Provide an even number of variadic arguments that can be divided into pairs.",
            ),
        );
    }
    let before = notices.len();
    let mut values = BTreeMap::new();
    for (i, pair) in pairs.enumerate() {
        let [(kt, key), (vt, value)] = pair else {
            unreachable!()
        };
        let pos = i * 2 + 1;
        if *key == Value::Null {
            return Err(SqlError::new(
                "XX000",
                format!("name at variadic position {pos} is null"),
            ));
        }
        if normalized(*kt) != Type::Text {
            return Err(SqlError::new(
                "XX000",
                format!(
                    "name at variadic position {pos} has type {}, expected type text",
                    kt.display_name()
                ),
            ));
        }
        let Value::Text(key) = key else {
            return Err(SqlError::new(
                "0A000",
                "unsupported statistics argument name representation",
            ));
        };
        if *value == Value::Null || key.eq_ignore_ascii_case("version") {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        let Some(want) = expected(&lower) else {
            notices.push(SqlError::new(
                "01000",
                format!("unrecognized argument name: \"{key}\""),
            ));
            continue;
        };
        let actual = normalized(*vt);
        if actual != want {
            notices.push(SqlError::new(
                "01000",
                format!(
                    "argument \"{key}\" has type {}, expected type {}",
                    actual.display_name(),
                    want.display_name()
                ),
            ));
            continue;
        }
        values.insert(lower, value.clone());
    }
    let schema = text("schemaname", values.remove("schemaname").as_ref())?;
    let name = text("relname", values.remove("relname").as_ref())?;
    let attname = values
        .remove("attname")
        .map(|v| text("attname", Some(&v)))
        .transpose()?;
    let attnum = match values.remove("attnum") {
        Some(Value::Integer(i)) => Some(i as i16),
        None => None,
        _ => {
            return Err(SqlError::new(
                "0A000",
                "unsupported attribute number representation",
            ));
        }
    };
    let inherited = match values.remove("inherited") {
        Some(Value::Bool(flag)) => Some(flag),
        None => None,
        _ => {
            return Err(SqlError::new(
                "0A000",
                "unsupported inheritance flag representation",
            ));
        }
    };
    Ok(Stats {
        schema,
        name,
        attname,
        attnum,
        inherited,
        values,
        success: before == notices.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    type Arg = (Type, Value);
    fn text(s: &str) -> Arg {
        (Type::Unknown, Value::Text(s.into()))
    }
    fn int(i: i64) -> Arg {
        (Type::Int4, Value::Integer(i))
    }
    fn restore(extra: &[Arg], warnings: &mut Vec<Notice>) -> Result<Stats> {
        let mut args = vec![
            text("schemaname"),
            text("public"),
            text("RELNAME"),
            text("example"),
        ];
        args.extend_from_slice(extra);
        parse(false, &args, warnings)
    }
    #[test]
    fn typed_pairs_skip_nulls_and_retain_last_valid_value() {
        let mut warnings = vec![];
        let args = restore(
            &[
                text("attnum"),
                (Type::Int2, Value::Integer(1)),
                text("inherited"),
                (Type::Bool, Value::Bool(false)),
                text("version"),
                int(150000),
                text("avg_width"),
                int(5),
                text("AVG_WIDTH"),
                int(7),
                text("avg_width"),
                (Type::Text, Value::Null),
                text("avg_width"),
                text("bad"),
                text("bogus"),
                int(1),
            ],
            &mut warnings,
        )
        .unwrap();
        assert!(!args.success);
        assert_eq!(args.schema, "public");
        assert_eq!(args.name, "example");
        assert_eq!(args.attnum, Some(1));
        assert!(!args.require_inherited().unwrap());
        assert_eq!(
            args.values,
            BTreeMap::from([("avg_width".into(), Value::Integer(7))])
        );
        assert_eq!(warnings.len(), 2);
        assert_eq!(
            warnings[0].message,
            "argument \"avg_width\" has type text, expected type integer"
        );
        assert_eq!(warnings[1].message, "unrecognized argument name: \"bogus\"");
    }
    #[test]
    fn preserve_real_arrays_for_column_checks() {
        let freqs =
            super::super::array::input("{0.3,NULL}", Element::Float4, true, Default::default())
                .unwrap();
        let v = Value::Array(Box::new(freqs));
        let mut warnings = vec![missing("earlier")];
        let args = restore(
            &[
                text("attname"),
                text("x"),
                text("most_common_freqs"),
                (Type::Array(Element::Float4), v.clone()),
            ],
            &mut warnings,
        )
        .unwrap();
        assert!(args.success);
        assert_eq!(args.attname.as_deref(), Some("x"));
        assert_eq!(args.values["most_common_freqs"], v);
        assert_eq!(args.require_inherited().unwrap_err().code, "22023");
    }
    #[test]
    fn leave_attribute_resolution_to_relation_lookup() {
        let mut warnings = vec![];
        let args = restore(&[text("attnum"), int(1)], &mut warnings).unwrap();
        assert_eq!(args.attnum, None);
        assert_eq!(args.attname, None);
        assert_eq!(
            warnings[0].message,
            "argument \"attnum\" has type integer, expected type smallint"
        );
        let both = restore(
            &[
                text("attnum"),
                (Type::Int2, Value::Integer(1)),
                text("attname"),
                text("x"),
            ],
            &mut warnings,
        )
        .unwrap();
        assert!(both.attnum.is_some() && both.attname.is_some());
    }
    #[test]
    fn malformed_arguments_are_errors() {
        let mut warnings = vec![];
        assert!(
            restore(&[text("attname")], &mut warnings)
                .unwrap_err()
                .hint
                .is_some()
        );
        for arg in [int(1), (Type::Unknown, Value::Null)] {
            let err = restore(&[arg, int(1)], &mut warnings).unwrap_err();
            assert_eq!(err.code, "XX000");
            assert!(err.message.contains("position 5"));
        }
        let err = parse(false, &[text("relname"), int(3)], &mut warnings).unwrap_err();
        assert_eq!(warnings[0].code, "01000");
        assert_eq!(err.message, "argument \"schemaname\" must not be null");
        assert_eq!(parse(false, &[], &mut warnings).unwrap_err().code, "42883");
    }
    #[test]
    fn clear_requires_all_fields_before_lookup() {
        let mut args = [text("public"), text("missing"), text("n"), text("true")];
        let stats = parse(true, &args, &mut vec![]).unwrap();
        assert!(stats.require_inherited().unwrap());
        assert!(stats.values.is_empty());
        args[2].1 = Value::Null;
        assert_eq!(
            parse(true, &args, &mut vec![]).unwrap_err().message,
            "argument \"attname\" must not be null"
        );
    }
}
