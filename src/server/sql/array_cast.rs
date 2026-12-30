use super::types::*;

pub fn require_concrete(ty: Type) -> Result<()> {
    if matches!(
        ty,
        Type::Domain(
            super::domains::Domain::UserIntArray(_)
                | super::domains::Domain::UserText(_)
                | super::domains::Domain::UserVarchar(_)
        )
    ) {
        return Ok(());
    }
    // Canonical fixed-width hexadecimal MAC text has unsigned byte order.
    if ty.is_mac()
        || ty == super::txid::XID8
        || ty == super::tid::TYPE
        || ty == Type::Scalar(super::discovery::Kind::Time)
    {
        return Ok(());
    }
    if matches!(
        ty,
        Type::Record
            | Type::Domain(_)
            | Type::Scalar(_)
            | Type::Array(super::array::Element::Scalar(_) | super::array::Element::Domain(_))
    ) {
        return Err(SqlError::new("0A000", "scalar operators are unsupported"));
    }
    if ty == Type::Array(super::array::Element::Json) {
        return Err(SqlError::new(
            "42883",
            "could not identify an equality operator for type json",
        ));
    }
    if matches!(
        ty,
        Type::AnyArray
            | Type::AnyRange
            | Type::Any
            | Type::AnyCompatible
            | Type::AnyCompatibleArray
            | Type::AnyCompatibleRange
            | Type::AnyMultiRange
            | Type::AnyCompatibleMultiRange
            | Type::AnyElement
            | Type::AnyEnum
    ) {
        return Err(SqlError::new(
            "0A000",
            format!(
                "operators on polymorphic {} results are not supported",
                ty.name()
            ),
        ));
    }
    Ok(())
}

pub fn validate(source: Type, target: Type) -> Result<()> {
    if super::discovery::vector_element(source).map(Type::Array) == Some(target) {
        return Ok(());
    }
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    match (source, target) {
        (Type::AnyArray, Type::AnyArray) | (Type::Unknown, Type::AnyArray) => Ok(()),
        (Type::Array(a), Type::Array(b)) if a == b => Ok(()),
        (Type::Array(a), Type::Array(b)) => {
            cast_mode(Value::Null, a.ty(), b.ty(), true)?;
            Ok(())
        }
        (Type::Array(_), Type::Text | Type::Name)
        | (Type::Text | Type::Name | Type::Unknown, Type::Array(_)) => Ok(()),
        (Type::AnyArray, Type::Text | Type::Name) => Ok(()),
        (Type::Array(_) | Type::AnyArray, _) | (_, Type::Array(_) | Type::AnyArray) => {
            Err(SqlError::new(
                "42846",
                format!(
                    "cannot cast type {} to {}",
                    source.display_name(),
                    target.display_name()
                ),
            ))
        }
        _ => Ok(()),
    }
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate(source, target)?;
    if value == Value::Null {
        return Ok(value);
    }
    if source == Type::AnyArray && target == Type::AnyArray {
        return Ok(value);
    }
    match (value, target) {
        (_, Type::AnyArray) => Err(SqlError::new(
            "0A000",
            "cannot accept a value of type anyarray",
        )),
        (Value::Text(text), Type::Array(element)) => Ok(Value::Array(Box::new(
            super::array::input(&text, element, explicit, context)?,
        ))),
        (Value::Array(mut value), Type::Array(element)) => {
            let source = value.element.ty();
            value.values = value
                .values
                .into_iter()
                .map(|v| cast_context(v, source, element.ty(), explicit, context))
                .collect::<Result<_>>()?;
            value.element = element;
            Ok(Value::Array(value))
        }
        (Value::Array(value), Type::Text | Type::Name | Type::Varchar(_)) => cast_context(
            Value::Text(super::array::output(&value, context)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid array cast value")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, array, parameters, parser, run};

    #[test]
    fn arrays_charge_parameter_and_snapshot_payloads() {
        let text = format!("{{{}}}", vec!["1"; 10_000].join(","));
        let value = Value::Array(Box::new(
            array::input(
                &text,
                array::Element::Int4,
                false,
                EvaluationContext::default(),
            )
            .unwrap(),
        ));
        // Cloning shrinks parsing scratch capacity to the retained element count.
        let value = value.clone();
        let count = (32 * 1024 * 1024) / value.bytes() + 1;
        assert!(count <= parameters::MAX_PARAMETERS);
        assert_eq!(
            parameters::validate(
                &vec![Type::Array(array::Element::Int4); count],
                &vec![value; count]
            )
            .unwrap_err()
            .code,
            "54000"
        );

        let mut catalog = Catalog::default();
        run("CREATE TABLE arrays_budget (items text[])", &mut catalog).unwrap();
        run("INSERT INTO arrays_budget VALUES ('{}')", &mut catalog).unwrap();
        let parser::Statement::Select(query) =
            parser::parse("SELECT items FROM arrays_budget").unwrap()
        else {
            panic!("SELECT expected")
        };
        let budget = catalog
            .snapshot_for_select(&query, 1 << 20)
            .unwrap()
            .payload_bytes();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, budget - 1)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        run("DROP TABLE arrays_budget", &mut catalog).unwrap();
        run("CREATE TABLE arrays_budget (items text[])", &mut catalog).unwrap();
        run(
            &format!(
                "INSERT INTO arrays_budget VALUES ('{{{}}}')",
                "x".repeat(4096)
            ),
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, budget)
                .err()
                .unwrap()
                .code,
            "54000"
        );
    }

    #[test]
    fn polymorphic_results_do_not_invent_operators_or_storage() {
        let mut catalog = Catalog::default();
        for sql in [
            "SELECT array_in('{1}',23,-1) = array_in('{1}',20,-1)",
            "SELECT DISTINCT array_in('{1}',23,-1)",
            "SELECT array_in('{1}',23,-1) ORDER BY 1",
            "SELECT NULLIF(array_in('{1}',23,-1), array_in('{1}',23,-1))",
            "SELECT GREATEST(array_in('{1}',23,-1))",
            "SELECT array_in('{1}',23,-1) IN (array_in('{1}',23,-1))",
            "SELECT '{}'::regclass[]",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        }
        assert_eq!(
            run("CREATE TABLE bad_array (items anyarray)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42P16"
        );
    }
}
