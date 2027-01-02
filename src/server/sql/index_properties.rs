use super::{
    bind::{Bound, Kind, coerce},
    functions::Function,
    types::*,
};

#[derive(Debug, Default)]
pub(crate) struct Properties {
    pub method: &'static str,
    pub keys: usize,
    pub order: Vec<(bool, bool)>,
    pub distance: bool,
    pub returnable: bool,
}

pub(super) fn bind(
    function: Function,
    name: &str,
    mut args: Vec<Bound>,
    position: usize,
) -> Result<Bound> {
    let invalid =
        || SqlError::new("42883", format!("unsupported signature for {name}")).at(position);
    let column = function == Function::IndexColumnProperty;
    if args.len() != if column { 3 } else { 2 } {
        return Err(invalid());
    }
    let first = match args[0].ty {
        Type::Unknown if function != Function::IndexAmProperty => Type::Text,
        Type::Oid | Type::Regclass | Type::Unknown | Type::Int4 | Type::Int2 | Type::Int8 => {
            Type::Oid
        }
        _ => return Err(invalid()),
    };
    args[0] = coerce(args[0].clone(), first)?;
    if column {
        if !matches!(args[1].ty, Type::Int4 | Type::Int2 | Type::Unknown) {
            return Err(invalid());
        }
        args[1] = coerce(args[1].clone(), Type::Int4)?;
    }
    let property = args.pop().unwrap();
    if !matches!(
        property.ty,
        Type::Text | Type::Varchar(_) | Type::Name | Type::Unknown
    ) {
        return Err(invalid());
    }
    args.push(coerce(property, Type::Text)?);
    Ok(Bound {
        kind: Kind::ColumnFunction(function, args),
        ty: Type::Bool,
        label: name.to_owned(),
    })
}

pub(super) fn evaluate(
    function: Function,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let oid = match &args[0] {
        Value::Integer(n) => *n as u32,
        Value::Text(name) => {
            super::regclass::input_with_path(name, context.relations, context.search_path)?
        }
        _ => return Err(SqlError::new("XX000", "invalid property OID")),
    };
    let Some(Value::Text(raw)) = args.last() else {
        return Err(SqlError::new("XX000", "invalid property name"));
    };
    let property = raw.to_ascii_lowercase();
    let answer = if function == Function::IndexAmProperty {
        let Some(&(_, method, _, _)) = super::type_metadata::ACCESS_METHODS
            .iter()
            .find(|m| m.0 == oid && m.3 == b'i')
        else {
            return Ok(Value::Null);
        };
        match property.as_str() {
            "can_order" | "can_unique" => method == "btree",
            "can_multi_col" => !matches!(method, "hash" | "spgist"),
            "can_exclude" => !matches!(method, "gin" | "brin"),
            "can_include" => matches!(method, "btree" | "gist" | "spgist"),
            _ => return Ok(Value::Null),
        }
    } else {
        let Some(index) = context.relations.and_then(|r| {
            r.temporary_indexes
                .as_ref()
                .and_then(|temp| temp.entries.get(&oid))
                .or_else(|| r.indexes.get(oid))
        }) else {
            return Ok(Value::Null);
        };
        let p = &index.properties;
        let method = p.method;
        if function == Function::IndexProperty {
            match property.as_str() {
                "clusterable" => matches!(method, "btree" | "gist"),
                "index_scan" => !matches!(method, "gin" | "brin"),
                "bitmap_scan" => true,
                "backward_scan" => matches!(method, "btree" | "hash"),
                _ => return Ok(Value::Null),
            }
        } else {
            let Value::Integer(n) = args[1] else {
                return Ok(Value::Null);
            };
            if n <= 0 || n as usize > index.columns.len() {
                return Ok(Value::Null);
            }
            let slot = n as usize - 1;
            let key = slot < p.keys;
            let ordered = method == "btree";
            let (desc, nulls_first) = p.order.get(slot).copied().unwrap_or_default();
            match property.as_str() {
                "asc" if key => ordered && !desc,
                "desc" if key => ordered && desc,
                "nulls_first" if key => ordered && nulls_first,
                "nulls_last" if key => ordered && !nulls_first,
                "orderable" => key && ordered,
                "distance_orderable" => key && p.distance,
                "returnable" => !key || ordered || p.returnable,
                "search_array" if key => ordered,
                "search_nulls" if key => !matches!(method, "hash" | "gin"),
                _ => return Ok(Value::Null),
            }
        }
    };
    Ok(Value::Bool(answer))
}
