use super::types::*;

pub fn input(value: &str) -> Result<u32> {
    if value == "-" {
        return Ok(0);
    }
    // regprocin only delegates all-digit spellings to oidin. Signed and
    // whitespace-padded numbers instead go through function name resolution.
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return super::oid::parse(value);
    }
    let names = identifiers(value)?;
    let name = match names.as_slice() {
        [name] => Some(name),
        [schema, name] if schema == "pg_catalog" => Some(name),
        [_, _] => None,
        [_, _, _] => {
            return Err(SqlError::new(
                "0A000",
                "database-qualified procedure names are not supported",
            ));
        }
        _ => {
            return Err(SqlError::new(
                "42601",
                format!(
                    "improper qualified name (too many dotted names): {}",
                    names.join(".")
                ),
            ));
        }
    };
    if let Some(oid) = name.and_then(|n| super::conversion_catalog::lookup(n)) {
        return Ok(oid);
    }
    if let Some((oid, ambiguous)) = name.and_then(|n| super::aggregate_catalog::lookup(n)) {
        if ambiguous {
            return Err(SqlError::new(
                "42725",
                format!("more than one function named \"{value}\""),
            ));
        }
        return Ok(oid);
    }
    // Overloaded PostgreSQL functions cannot be resolved by name alone.
    if name.is_some_and(|name| {
        matches!(
            name.as_str(),
            "substr"
                | "trunc"
                | "area"
                | "center"
                | "point"
                | "lseg"
                | "has_schema_privilege"
                | "format"
                | "regexp_match"
                | "regexp_matches"
                | "regexp_split_to_array"
                | "regexp_split_to_table"
                | "regexp_count"
                | "regexp_instr"
                | "regexp_like"
                | "regexp_substr"
                | "regexp_replace"
                | "position"
                | "bit_count"
                | "get_bit"
                | "set_bit"
                | "md5"
                | "pg_get_expr"
                | "enum_range"
                | "abs"
                | "pg_size_pretty"
                | "gcd"
                | "lcm"
                | "char_length"
                | "octet_length"
                | "setweight"
                | "to_tsvector"
                | "to_tsquery"
                | "ts_rank_cd"
        )
    }) {
        return Err(SqlError::new(
            "42725",
            format!("more than one function named \"{value}\""),
        ));
    }
    name.and_then(|name| {
        super::functions::named(name)
            .map(|function| function as u32)
            .or_else(|| super::type_metadata::lookup(name))
    })
    .ok_or_else(|| SqlError::new("42883", format!("function \"{value}\" does not exist")))
}

pub fn output(value: u32) -> String {
    if let Some(name) = super::operator::builtin(value) {
        return name.into();
    }
    if let Some((name, true)) = super::aggregate_catalog::name(value) {
        return format!("pg_catalog.{}", super::regclass::quote(name));
    }
    if value == 0 {
        "-".into()
    } else if let Some(
        name @ ("substr"
        | "trunc"
        | "area"
        | "center"
        | "point"
        | "lseg"
        | "has_schema_privilege"
        | "format"
        | "regexp_match"
        | "regexp_matches"
        | "regexp_split_to_array"
        | "regexp_split_to_table"
        | "regexp_count"
        | "regexp_instr"
        | "regexp_like"
        | "regexp_substr"
        | "regexp_replace"
        | "position"
        | "bit_count"
        | "get_bit"
        | "set_bit"
        | "md5"
        | "pg_get_expr"
        | "enum_range"
        | "abs"
        | "pg_size_pretty"
        | "gcd"
        | "lcm"
        | "char_length"
        | "octet_length"
        | "setweight"
        | "to_tsvector"
        | "to_tsquery"
        | "ts_rank_cd"),
    ) = super::functions::name_for_oid(value)
    {
        format!("pg_catalog.{}", super::regclass::quote(name))
    } else {
        super::functions::name_for_oid(value)
            .map(super::regclass::quote)
            .unwrap_or_else(|| value.to_string())
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source != Type::Regproc && target != Type::Regproc {
        return Ok(());
    }
    if source == target
        || matches!(
            (source, target),
            (
                Type::Unknown
                    | Type::Text
                    | Type::Name
                    | Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Oid,
                Type::Regproc
            ) | (
                Type::Regproc,
                Type::Text | Type::Name | Type::Int4 | Type::Int8 | Type::Oid
            )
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

fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

pub(super) fn identifiers(value: &str) -> Result<Vec<String>> {
    let invalid = || SqlError::new("42602", "invalid name syntax");
    let bytes = value.as_bytes();
    let mut pos = 0;
    let mut names = Vec::with_capacity(4);
    while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
        pos += 1;
    }
    if pos == bytes.len() {
        return Err(invalid());
    }
    loop {
        let mut name = String::new();
        if bytes.get(pos) == Some(&b'"') {
            pos += 1;
            let mut truncated = false;
            loop {
                let byte = *bytes.get(pos).ok_or_else(invalid)?;
                if byte == b'"' {
                    pos += 1;
                    if bytes.get(pos) != Some(&b'"') {
                        break;
                    }
                }
                let character = value[pos..].chars().next().ok_or_else(invalid)?;
                // Identifier truncation is UTF8-safe and silent. Continue
                // parsing the full spelling to detect malformed suffixes.
                if !truncated && name.len() + character.len_utf8() <= 63 {
                    name.push(character);
                } else {
                    truncated = true;
                }
                pos += character.len_utf8();
            }
        } else {
            let start = pos;
            while bytes
                .get(pos)
                .is_some_and(|b| *b != b'.' && !whitespace(*b))
            {
                pos += 1;
            }
            if pos == start {
                return Err(invalid());
            }
            let mut end = (start + 63).min(pos);
            while !value.is_char_boundary(end) {
                end -= 1;
            }
            name = value[start..end].to_ascii_lowercase();
        }
        // Four slots suffice to reject overqualification. Append subsequent
        // names to the error spelling without allocating a Vec entry per dot.
        if names.len() < 4 {
            names.push(name);
        } else {
            names[3].push('.');
            names[3].push_str(&name);
        }
        while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
            pos += 1;
        }
        match bytes.get(pos) {
            None => return Ok(names),
            Some(b'.') => {
                pos += 1;
                while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
                    pos += 1;
                }
            }
            _ => return Err(invalid()),
        }
    }
}

pub fn input_with_context(value: &str, context: EvaluationContext) -> Result<u32> {
    if value != "-" && !value.bytes().all(|b| b.is_ascii_digit()) {
        let names = identifiers(value)?;
        let target = match names.as_slice() {
            [name] if context.search_path == super::SearchPath::Public => {
                Some(("public", name.as_str()))
            }
            [schema, name] => Some((schema.as_str(), name.as_str())),
            _ => None,
        };
        if let Some((schema, name)) = target {
            if let Some(r) = context.routines {
                let mut candidates = r.named(schema, name).map(|(oid, _)| oid).chain(
                    r.aggregates.iter().filter_map(|(&oid, a)| {
                        (a.schema == schema && a.name == name).then_some(oid)
                    }),
                );
                if let Some(oid) = candidates.next() {
                    if candidates.next().is_some() {
                        return Err(SqlError::new(
                            "42725",
                            format!("more than one function named \"{value}\""),
                        ));
                    }
                    return Ok(oid);
                }
            }
        }
    }
    if value != "-" && !value.bytes().all(|b| b.is_ascii_digit()) {
        let names = identifiers(value)?;
        let (schema, name) = match names.as_slice() {
            [name] => (None, Some(name.as_str())),
            [schema, name] => (Some(schema.as_str()), Some(name.as_str())),
            _ => (None, None),
        };
        if let Some(kind) = name.and_then(super::vector_functions::named) {
            return context
                .enums
                .filter(|_| context.search_path.public_visible(schema))
                .and_then(|r| r.vector.input_oid(kind))
                .ok_or_else(|| {
                    SqlError::new("42883", format!("function \"{value}\" does not exist"))
                });
        }
    }
    if context.enums.is_some_and(|r| r.unaccent.is_some()) {
        let names = identifiers(value)?;
        let visible = match names.as_slice() {
            [name] => name == "unaccent" && context.search_path.public_visible(None),
            [schema, name] => {
                name == "unaccent" && context.search_path.public_visible(Some(schema))
            }
            _ => false,
        };
        if visible {
            // PostgreSQL has both text and regdictionary/text overloads.
            return Err(SqlError::new(
                "42725",
                format!("more than one function named \"{value}\""),
            ));
        }
    }
    if let Some(hstore) = context.enums.and_then(|r| r.hstore.as_ref()) {
        let names = identifiers(value)?;
        let (schema, name) = match names.as_slice() {
            [name] => (None, Some(name)),
            [schema, name] => (Some(schema.as_str()), Some(name)),
            _ => (None, None),
        };
        if let Some(name) = name {
            if context.search_path.public_visible(schema) {
                if let Some(oid) = hstore.functions.get(name) {
                    if matches!(name.as_str(), "hstore" | "delete") {
                        return Err(SqlError::new(
                            "42725",
                            format!("more than one function named \"{value}\""),
                        ));
                    }
                    return Ok(*oid);
                }
            }
        }
    }
    if let Some(trigram) = context.enums.and_then(|r| r.pg_trgm.as_ref()) {
        let names = identifiers(value)?;
        let (schema, name) = match names.as_slice() {
            [name] => (None, Some(name)),
            [schema, name] => (Some(schema.as_str()), Some(name)),
            _ => (None, None),
        };
        if let Some(name) = name {
            if context.search_path.public_visible(schema) {
                if let Some(oid) = trigram.functions.get(name) {
                    return Ok(*oid);
                }
            }
        }
    }
    input(value)
}
pub fn output_with_context(oid: u32, context: EvaluationContext) -> String {
    if let Some(a) = context.routines.and_then(|r| r.aggregates.get(&oid)) {
        let name = super::regclass::quote(&a.name);
        if context.search_path.public_visible(None)
            && a.schema == "public"
            && !context.routines.is_some_and(|r| {
                r.aggregates
                    .values()
                    .filter(|b| b.schema == a.schema && b.name == a.name)
                    .count()
                    > 1
                    || r.named(&a.schema, &a.name).next().is_some()
            })
        {
            return name;
        }
        return format!("{}.{}", super::regclass::quote(&a.schema), name);
    }
    if let Some(definition) = context.routines.and_then(|r| r.definitions.get(&oid)) {
        let quote = super::regclass::quote;
        return if definition.schema == "public"
            && context.search_path == super::SearchPath::Public
            && !context.routines.is_some_and(|r| {
                r.named(&definition.schema, &definition.name)
                    .nth(1)
                    .is_some()
            }) {
            quote(&definition.name)
        } else {
            format!("{}.{}", quote(&definition.schema), quote(&definition.name))
        };
    }
    if let Some(registry) = context.enums {
        for (kind, name) in [
            (super::vector_catalog::Kind::Dense, "vector_in"),
            (super::vector_catalog::Kind::Half, "halfvec_in"),
        ] {
            if registry.vector.input_oid(kind) == Some(oid) {
                return if context.search_path.public_visible(None) {
                    name.into()
                } else {
                    format!("public.{name}")
                };
            }
        }
    }
    if context
        .enums
        .and_then(|r| r.unaccent.as_ref())
        .is_some_and(|u| u.functions.get("unaccent") == Some(&oid))
    {
        return "public.unaccent".into();
    }
    if let Some(hstore) = context.enums.and_then(|r| r.hstore.as_ref()) {
        if let Some((name, _)) = hstore.functions.iter().find(|(_, id)| **id == oid) {
            return if context.search_path == super::SearchPath::Empty
                || matches!(name.as_str(), "hstore" | "delete")
            {
                format!("public.{name}")
            } else {
                name.clone()
            };
        }
    }
    if let Some(trigram) = context.enums.and_then(|r| r.pg_trgm.as_ref()) {
        if let Some((name, _)) = trigram.functions.iter().find(|(_, id)| **id == oid) {
            return if context.search_path == super::SearchPath::Empty {
                format!("public.{name}")
            } else {
                name.clone()
            };
        }
    }
    output(oid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn procedure_input_resolves_only_actual_functions() {
        for spelling in [
            "booleq",
            "BOOLEQ",
            " pg_catalog . BOOLEQ ",
            "\"pg_catalog\".\"booleq\"",
        ] {
            assert_eq!(input(spelling).unwrap(), 60);
        }
        assert_eq!(input("version").unwrap(), 89);
        assert_eq!(output(89), "version");
        assert_eq!(input("boolout").unwrap(), 1243);
        assert_eq!(output(1243), "boolout");
        for spelling in ["missing_boolout", "public.booleq", "\"BOOLEQ\"", "\"\""] {
            assert_eq!(input(spelling).unwrap_err().code, "42883", "{spelling}");
        }
        assert_eq!(output(0), "-");
        assert_eq!(output(60), "booleq");
        assert_eq!(output(u32::MAX), "4294967295");
    }

    #[test]
    fn numeric_path_is_narrower_than_oid_input() {
        assert_eq!(input("-").unwrap(), 0);
        assert_eq!(input("0").unwrap(), 0);
        assert_eq!(input("060").unwrap(), 48);
        assert_eq!(input("08").unwrap_err().code, "22P02");
        assert_eq!(input("4294967296").unwrap_err().code, "22003");
        for spelling in ["+60", "-1", " 60 ", "0x3c"] {
            assert_eq!(input(spelling).unwrap_err().code, "42883", "{spelling}");
        }
    }

    #[test]
    fn identifier_syntax_and_allocation_are_bounded() {
        for spelling in [
            "",
            " ",
            ".booleq",
            "pg_catalog.",
            "\"booleq",
            "\"booleq\"junk",
            "a b",
        ] {
            assert_eq!(input(spelling).unwrap_err().code, "42602", "{spelling}");
        }
        assert_eq!(identifiers("\"a\"\"b\"").unwrap(), ["a\"b"]);
        assert_eq!(identifiers("\"\"").unwrap(), [""]);
        let long = format!("{}éz", "x".repeat(62));
        assert_eq!(identifiers(&long).unwrap(), ["x".repeat(62)]);
        assert_eq!(
            identifiers(&format!("\"{long}\"")).unwrap(),
            ["x".repeat(62)]
        );
        assert_eq!(identifiers(&"x.".repeat(1000)).unwrap_err().code, "42602");
        assert_eq!(
            identifiers(&format!("{}x", "x.".repeat(1000)))
                .unwrap()
                .len(),
            4
        );
        assert_eq!(input("a.b.c.d").unwrap_err().code, "42601");
        assert_eq!(
            input("postgres.pg_catalog.booleq").unwrap_err().code,
            "0A000"
        );
    }

    #[test]
    fn stored_and_bound_procedures_preserve_unsigned_identity() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE procedures (p regproc)", &mut catalog).unwrap();
        run(
            "INSERT INTO procedures VALUES ('booleq'), ('4294967295'), ('-'), (NULL)",
            &mut catalog,
        )
        .unwrap();
        catalog.validate().unwrap();
        super::super::parameters::validate(&[Type::Regproc], &[Value::Procedure(u32::MAX)])
            .unwrap();
        assert!(
            super::super::parameters::validate(&[Type::Regproc], &[Value::Integer(60)]).is_err()
        );
        for invalid in [-1_i64, 4294967296] {
            let mut json = serde_json::to_value(&catalog).unwrap();
            json["tables"]["procedures"]["rows"][0][0]["Procedure"] = invalid.into();
            assert!(serde_json::from_value::<Catalog>(json).is_err());
        }
        let mut json = serde_json::to_value(&catalog).unwrap();
        json["tables"]["procedures"]["rows"][0][0] = serde_json::json!({"Integer": 60});
        assert!(
            serde_json::from_value::<Catalog>(json)
                .unwrap()
                .validate()
                .is_err()
        );
        assert_ne!(Value::Procedure(0), Value::Null);
    }

    #[test]
    fn procedure_casts_distinguish_bit_patterns_and_numeric_ranges() {
        assert_eq!(
            cast(Value::Integer(-1), Type::Int4, Type::Regproc).unwrap(),
            Value::Procedure(u32::MAX)
        );
        assert_eq!(
            cast(Value::Integer(-1), Type::Int8, Type::Regproc)
                .unwrap_err()
                .code,
            "22003"
        );
        assert_eq!(
            cast(Value::Procedure(u32::MAX), Type::Regproc, Type::Int4).unwrap(),
            Value::Integer(-1)
        );
        assert_eq!(
            cast(Value::Procedure(u32::MAX), Type::Regproc, Type::Int8).unwrap(),
            Value::Integer(4294967295)
        );
        for unsupported in [Type::Bool, Type::Char] {
            assert_eq!(
                cast(Value::Null, unsupported, Type::Regproc)
                    .unwrap_err()
                    .code,
                "42846"
            );
            assert_eq!(
                cast(Value::Null, Type::Regproc, unsupported)
                    .unwrap_err()
                    .code,
                "42846"
            );
        }
    }
}
