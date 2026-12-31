//! Typed relation statistics arguments from PostgreSQL 18.7 stat_utils.c
//! and relation_stats.c. The caller resolves names and applies the update.
use super::{Notice, SqlError, Type, Value, types::Result};

#[derive(Debug)]
pub(super) struct Stats {
    pub(super) schema: String,
    pub(super) name: String,
    pub(super) pages: Option<i32>,
    pub(super) tuples: Option<f32>,
    pub(super) visible: Option<i32>,
    pub(super) frozen: Option<i32>,
    pub(super) success: bool,
}

fn required(name: &str, value: Option<&Value>) -> Result<String> {
    match value {
        Some(Value::Text(s)) => Ok(s.clone()),
        None | Some(Value::Null) => Err(SqlError::new(
            "22023",
            format!("argument \"{name}\" must not be null"),
        )),
        _ => Err(SqlError::new(
            "0A000",
            "unsupported relation statistics name representation",
        )),
    }
}

fn normalized(ty: Type) -> Type {
    match ty {
        Type::Unknown | Type::Collated(_) => Type::Text,
        _ => ty,
    }
}

pub(super) fn parse(
    clear: bool,
    args: &[(Type, Value)],
    notices: &mut Vec<Notice>,
) -> Result<Stats> {
    if clear {
        let [(a, schema), (b, name)] = args else {
            return Err(SqlError::new(
                "42883",
                "pg_clear_relation_stats requires two text arguments",
            ));
        };
        if normalized(*a) != Type::Text || normalized(*b) != Type::Text {
            return Err(SqlError::new(
                "42883",
                format!(
                    "function pg_clear_relation_stats({}, {}) does not exist",
                    a.display_name(),
                    b.display_name()
                ),
            ));
        }
        return Ok(Stats {
            schema: required("schemaname", Some(schema))?,
            name: required("relname", Some(name))?,
            pages: Some(0),
            tuples: Some(-1.),
            visible: Some(0),
            frozen: Some(0),
            success: true,
        });
    }
    if args.is_empty() {
        return Err(SqlError::new(
            "42883",
            "function pg_restore_relation_stats() does not exist",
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
    let (mut schema, mut name) = (None, None);
    let (mut pages, mut tuples, mut visible, mut frozen) = (None, None, None, None);
    for (i, pair) in pairs.enumerate() {
        let [(key_ty, key), (ty, value)] = pair else {
            unreachable!()
        };
        let position = 2 * i + 1;
        if *key == Value::Null {
            return Err(SqlError::new(
                "XX000",
                format!("name at variadic position {position} is null"),
            ));
        }
        if normalized(*key_ty) != Type::Text {
            return Err(SqlError::new(
                "XX000",
                format!(
                    "name at variadic position {position} has type {}, expected type text",
                    key_ty.display_name()
                ),
            ));
        }
        let Value::Text(key) = key else {
            return Err(SqlError::new(
                "0A000",
                "unsupported statistics argument name representation",
            ));
        };
        if *value == Value::Null {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        let expected = match lower.as_str() {
            "version" => continue,
            "schemaname" | "relname" => Type::Text,
            "relpages" | "relallvisible" | "relallfrozen" => Type::Int4,
            "reltuples" => Type::Float4,
            _ => {
                notices.push(SqlError::new(
                    "01000",
                    format!("unrecognized argument name: \"{key}\""),
                ));
                continue;
            }
        };
        let actual = normalized(*ty);
        if actual != expected {
            notices.push(SqlError::new(
                "01000",
                format!(
                    "argument \"{key}\" has type {}, expected type {}",
                    actual.display_name(),
                    expected.display_name()
                ),
            ));
            continue;
        }
        match (lower.as_str(), value) {
            ("schemaname", _) => schema = Some(value),
            ("relname", _) => name = Some(value),
            ("relpages", Value::Integer(n)) => pages = Some(*n as i32),
            ("relallvisible", Value::Integer(n)) => visible = Some(*n as i32),
            ("relallfrozen", Value::Integer(n)) => frozen = Some(*n as i32),
            ("reltuples", Value::Float4(f)) => tuples = Some(f.get()),
            _ => {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported statistics argument representation",
                ));
            }
        }
    }
    let schema = required("schemaname", schema)?;
    let name = required("relname", name)?;
    // Check only the last typed non-null value of a repeated argument.
    if let Some(n) = tuples {
        if !n.is_finite() || n < -1.0 {
            let reason = if n.is_finite() {
                "not be less than -1.0"
            } else {
                "be a finite value"
            };
            notices.push(SqlError::new(
                "22023",
                format!("argument \"reltuples\" must {reason}"),
            ));
            tuples = None;
        }
    }
    Ok(Stats {
        schema,
        name,
        pages,
        tuples,
        visible,
        frozen,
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
    fn int(n: i32) -> Arg {
        (Type::Int4, Value::Integer(n.into()))
    }
    fn real(n: f32) -> Arg {
        (
            Type::Float4,
            Value::Float4(crate::sql::float4::Float4::new(n)),
        )
    }
    fn restore(extra: &[Arg], notices: &mut Vec<Notice>) -> Result<Stats> {
        let mut args = vec![text("SCHEMANAME"), text("S"), text("relname"), text("T")];
        args.extend_from_slice(extra);
        parse(false, &args, notices)
    }

    #[test]
    fn clear_resets_all_fields() {
        let stats = parse(true, &[text("s"), text("t")], &mut vec![]).unwrap();
        assert_eq!(
            (stats.pages, stats.tuples, stats.visible, stats.frozen),
            (Some(0), Some(-1.), Some(0), Some(0))
        );
        assert!(stats.success);
        let err = parse(true, &[text("s"), (Type::Text, Value::Null)], &mut vec![]).unwrap_err();
        assert_eq!(err.code, "22023");
    }

    #[test]
    fn partial_updates_survive_warnings() {
        let mut notices = vec![];
        let stats = restore(
            &[
                text("relpages"),
                int(-17),
                text("RELPAGES"),
                text("31"),
                text("relallvisible"),
                int(4),
                text("relallfrozen"),
                int(2),
                text("missing"),
                int(1),
            ],
            &mut notices,
        )
        .unwrap();
        assert!(!stats.success);
        assert_eq!(
            (stats.pages, stats.tuples, stats.visible, stats.frozen),
            (Some(-17), None, Some(4), Some(2))
        );
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0].code, "01000");
        assert_eq!(
            notices[0].message,
            "argument \"RELPAGES\" has type text, expected type integer"
        );
        assert_eq!(
            notices[1].message,
            "unrecognized argument name: \"missing\""
        );
    }

    #[test]
    fn nulls_skipped_and_last_typed_value_wins() {
        let mut notices = vec![SqlError::new("01000", "prior")];
        let stats = restore(
            &[
                text("version"),
                int(150000),
                text("reltuples"),
                real(f32::NAN),
                text("reltuples"),
                real(-1.),
                text("reltuples"),
                (Type::Text, Value::Null),
                text("unused"),
                (Type::Unknown, Value::Null),
            ],
            &mut notices,
        )
        .unwrap();
        assert!(stats.success);
        assert_eq!((stats.schema.as_str(), stats.name.as_str()), ("S", "T"));
        assert_eq!(stats.tuples, Some(-1.));
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn reject_nonfinite_and_low_tuple_counts() {
        for value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, -1.01] {
            let mut notices = vec![];
            let stats = restore(
                &[text("reltuples"), real(value), text("relpages"), int(17)],
                &mut notices,
            )
            .unwrap();
            assert!(!stats.success);
            assert_eq!(stats.tuples, None);
            assert_eq!(stats.pages, Some(17));
            assert_eq!(notices[0].code, "22023");
        }
    }

    #[test]
    fn malformed_pairs_fail_before_lookup() {
        let mut notices = vec![];
        let err = restore(&[text("odd")], &mut notices).unwrap_err();
        assert_eq!(err.code, "XX000");
        assert!(err.hint.is_some());
        for key in [int(2), (Type::Unknown, Value::Null)] {
            let err = restore(&[key, int(1)], &mut notices).unwrap_err();
            assert_eq!(err.code, "XX000");
            assert!(err.message.starts_with("name at variadic position 5 "));
        }
        let err = parse(false, &[text("schemaname"), int(42)], &mut notices).unwrap_err();
        assert_eq!(err.code, "22023");
        assert_eq!(err.message, "argument \"schemaname\" must not be null");
        assert_eq!(notices.len(), 1);
    }
}
