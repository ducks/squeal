use super::types::*;

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source != Type::Cstring && target != Type::Cstring {
        return Ok(());
    }
    if source == target
        || matches!(
            (source, target),
            (Type::Unknown | Type::Text | Type::Name, Type::Cstring)
                | (Type::Cstring, Type::Text | Type::Name)
        )
    {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn cstring_is_a_transient_value_not_a_storable_column() {
        let mut catalog = Catalog::default();
        assert_eq!(
            run("CREATE TABLE bad (value cstring)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42P16"
        );
        run("CREATE TABLE text_values (value text)", &mut catalog).unwrap();
        let mut json = serde_json::to_value(&catalog).unwrap();
        json["tables"]["text_values"]["columns"][0]["ty"] = "Cstring".into();
        let malformed: Catalog = serde_json::from_value(json).unwrap();
        assert!(malformed.validate().is_err());
        super::super::parameters::validate(&[Type::Cstring], &[Value::Text("hello".into())])
            .unwrap();
        assert!(
            super::super::parameters::validate(
                &[Type::Cstring],
                &[Value::Text("bad\0value".into())],
            )
            .is_err()
        );
    }

    #[test]
    fn cstring_casts_require_string_types_even_for_null() {
        for ty in [
            Type::Bool,
            Type::Int4,
            Type::Int8,
            Type::Oid,
            Type::Regproc,
            Type::Char,
        ] {
            assert_eq!(
                cast(Value::Null, Type::Cstring, ty).unwrap_err().code,
                "42846"
            );
            assert_eq!(
                cast(Value::Null, ty, Type::Cstring).unwrap_err().code,
                "42846"
            );
        }
        for ty in [Type::Text, Type::Name, Type::Cstring] {
            assert_eq!(
                cast(Value::Text("hello".into()), Type::Cstring, ty).unwrap(),
                Value::Text("hello".into())
            );
        }
    }
}
