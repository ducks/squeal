use super::parser::{Expr, ExprKind, Item, Select, Source};
use super::types::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct RelationNames {
    pub(crate) names: BTreeMap<String, u32>,
    pub(crate) enums: super::enums::Registry,
}

impl RelationNames {
    pub(crate) fn bytes(&self) -> usize {
        self.names
            .keys()
            .map(|name| name.len() + 160)
            .sum::<usize>()
            + self.enums.bytes()
    }
}

pub fn input(value: &str, relations: Option<&RelationNames>) -> Result<u32> {
    if value == "-" {
        return Ok(0);
    }
    if !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()) {
        return super::oid::parse(value);
    }
    let mut parts = super::regproc::identifiers(value)?;
    if parts.len() > 3 {
        return Err(SqlError::new(
            "42601",
            "improper qualified name (too many dotted names)",
        ));
    }
    if parts.len() == 3 {
        return Err(SqlError::new(
            "0A000",
            "database-qualified regclass names are not supported",
        ));
    }
    let relation = parts
        .pop()
        .ok_or_else(|| SqlError::new("42602", "invalid name syntax"))?;
    let name = super::relation::RelationName::new(parts.pop(), relation);
    if name.catalog_visible() {
        match name.name.as_str() {
            "pg_type" => return Ok(1247),
            "pg_range" => return Ok(3541),
            _ => {}
        }
    }
    let Some(relations) = relations else {
        return Err(SqlError::new(
            "0A000",
            "relation names require an explicit catalog-bound regclass cast",
        ));
    };
    if name.public_visible() {
        if let Some(oid) = relations.names.get(&name.name) {
            return Ok(*oid);
        }
    }
    Err(SqlError::new(
        "42P01",
        format!("relation \"{name}\" does not exist"),
    ))
}

fn quote(name: &str) -> String {
    let simple = name
        .bytes()
        .enumerate()
        .all(|(i, c)| c == b'_' || c.is_ascii_lowercase() || (i > 0 && c.is_ascii_digit()));
    if !name.is_empty() && simple && !super::keywords::QUOTED.contains(&name) {
        name.into()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

pub fn output(oid: u32, relations: Option<&RelationNames>) -> String {
    match oid {
        0 => return "-".into(),
        1247 => return "pg_type".into(),
        3541 => return "pg_range".into(),
        _ => {}
    }
    relations
        .and_then(|relations| relations.names.iter().find(|(_, id)| **id == oid))
        .map_or_else(|| oid.to_string(), |(name, _)| quote(name))
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source == target
        || matches!(
            (source, target),
            (
                Type::Unknown
                    | Type::Text
                    | Type::Name
                    | Type::Oid
                    | Type::Int2
                    | Type::Int4
                    | Type::Int8,
                Type::Regclass
            ) | (
                Type::Regclass,
                Type::Text | Type::Name | Type::Oid | Type::Int4 | Type::Int8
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

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    let target_base = target.string_cast_type();
    validate_cast(source.string_cast_type(), target_base)?;
    if value == Value::Null {
        return Ok(Value::Null);
    }
    if source == target {
        return Ok(value);
    }
    match (value, target_base) {
        (Value::Text(value), Type::Regclass) => {
            Ok(Value::Relation(input(&value, context.relations)?))
        }
        (Value::Integer(value), Type::Regclass) => Ok(Value::Relation(
            if matches!(source, Type::Int2 | Type::Int4) {
                value as u32
            } else {
                u32::try_from(value).map_err(|_| SqlError::new("22003", "OID out of range"))?
            },
        )),
        (Value::Relation(value), Type::Int4) => Ok(Value::Integer(value as i32 as i64)),
        (Value::Relation(value), Type::Oid | Type::Int8) => Ok(Value::Integer(i64::from(value))),
        (Value::Relation(value), Type::Text | Type::Name) => {
            let text = Value::Text(output(value, context.relations));
            super::types::cast_context(text, Type::Text, target, explicit, context)
        }
        _ => Err(SqlError::new("XX000", "invalid regclass cast value")),
    }
}

fn resolve_expr_collect(
    expr: &mut Expr,
    relations: &RelationNames,
    targets: &mut Vec<u32>,
) -> Result<()> {
    match &mut expr.kind {
        ExprKind::Cast(inner, target, _, _) => {
            resolve_expr_collect(inner, relations, targets)?;
            if *target == Type::Regclass {
                if let ExprKind::Literal(value, Type::Unknown) = &inner.kind {
                    let value = cast(
                        value.clone(),
                        Type::Unknown,
                        Type::Regclass,
                        true,
                        EvaluationContext::default().with_relations(relations),
                    )
                    .map_err(|error| error.at(inner.position))?;
                    if let (ExprKind::Literal(Value::Text(text), _), Value::Relation(oid)) =
                        (&inner.kind, &value)
                    {
                        if text != "-" && !text.bytes().all(|c| c.is_ascii_digit()) {
                            targets.push(*oid);
                        }
                    }
                    inner.kind = ExprKind::Literal(value, Type::Regclass);
                }
            }
        }
        ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, ..) => resolve_expr_collect(inner, relations, targets)?,
        ExprKind::Binary(_, left, right) => {
            resolve_expr_collect(left, relations, targets)?;
            resolve_expr_collect(right, relations, targets)?;
        }
        ExprKind::Call(_, args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => {
            for arg in args {
                resolve_expr_collect(arg, relations, targets)?;
            }
        }
        ExprKind::Case(branches, other) => {
            for (condition, value) in branches {
                resolve_expr_collect(condition, relations, targets)?;
                resolve_expr_collect(value, relations, targets)?;
            }
            resolve_expr_collect(other, relations, targets)?;
        }
        ExprKind::In(left, args, _) => {
            resolve_expr_collect(left, relations, targets)?;
            for arg in args {
                resolve_expr_collect(arg, relations, targets)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn source(source: &mut Source, relations: &RelationNames, targets: &mut Vec<u32>) -> Result<()> {
    match source {
        Source::Table(..) => {}
        Source::Function(_, args) => {
            for arg in args {
                resolve_expr_collect(arg, relations, targets)?;
            }
        }
        Source::Join(left, right, condition, _) => {
            self::source(left, relations, targets)?;
            self::source(right, relations, targets)?;
            resolve_expr_collect(condition, relations, targets)?;
        }
    }
    Ok(())
}

pub(crate) fn resolve_select(select: &mut Select, relations: &RelationNames) -> Result<Vec<u32>> {
    let mut targets = Vec::new();
    for item in &mut select.items {
        if let Item::Expr(expr, _) = item {
            resolve_expr_collect(expr, relations, &mut targets)?;
        }
    }
    for entry in &mut select.sources {
        source(entry, relations, &mut targets)?;
    }
    for expr in [&mut select.filter, &mut select.limit, &mut select.offset]
        .into_iter()
        .flatten()
    {
        resolve_expr_collect(expr, relations, &mut targets)?;
    }
    for (expr, _) in &mut select.order {
        resolve_expr_collect(expr, relations, &mut targets)?;
    }
    Ok(targets)
}

pub(crate) fn resolve_rows(rows: &mut [Vec<Expr>], relations: &RelationNames) -> Result<Vec<u32>> {
    let mut targets = Vec::new();
    for row in rows {
        for expr in row {
            resolve_expr_collect(expr, relations, &mut targets)?;
        }
    }
    Ok(targets)
}

pub(crate) fn validate_targets(targets: &[u32], relations: &RelationNames) -> Result<()> {
    if targets.iter().any(|oid| {
        !matches!(oid, 1247 | 3541) && !relations.names.values().any(|value| value == oid)
    }) {
        return Err(SqlError::new(
            "0A000",
            "prepared regclass target no longer exists; prepare the statement again",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn relation_input_and_output_preserve_identity_and_quote_names() {
        let names = RelationNames {
            names: BTreeMap::from([("select".into(), 16384), ("Mixed Case".into(), 16385)]),
            ..Default::default()
        };
        assert_eq!(input("public.select", Some(&names)).unwrap(), 16384);
        assert_eq!(input("\"Mixed Case\"", Some(&names)).unwrap(), 16385);
        assert_eq!(output(16384, Some(&names)), "\"select\"");
        assert_eq!(output(16385, Some(&names)), "\"Mixed Case\"");
        assert_eq!(input("01247", Some(&names)).unwrap(), 679);
        assert_eq!(input("-", Some(&names)).unwrap(), 0);
        assert_eq!(output(0, Some(&names)), "-");
        assert_eq!(output(u32::MAX, Some(&names)), "4294967295");
        for text in ["-1", "+1247", " 1247 "] {
            assert_eq!(input(text, Some(&names)).unwrap_err().code, "42P01");
        }
    }

    #[test]
    fn stored_relations_are_unsigned_values_without_implicit_dependencies() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE target (id int)", &mut catalog).unwrap();
        run("CREATE TABLE refs (r regclass)", &mut catalog).unwrap();
        run(
            "INSERT INTO refs VALUES ('target'::regclass), ('4294967295'::regclass), (NULL)",
            &mut catalog,
        )
        .unwrap();
        let before = run("SELECT r FROM refs", &mut catalog).unwrap();
        assert_eq!(
            before.rows[0][0]
                .wire_with_context(EvaluationContext::default().with_relations(&before.relations)),
            Some("target".into())
        );
        run("DROP TABLE target", &mut catalog).unwrap();
        run("CREATE TABLE target (id int)", &mut catalog).unwrap();
        let after = run("SELECT r FROM refs", &mut catalog).unwrap();
        assert_eq!(before.rows, after.rows);
        assert_ne!(
            before.relations.names["target"],
            after.relations.names["target"]
        );
        catalog.validate().unwrap();
    }

    #[test]
    fn regclass_parameter_inference_and_numeric_comparison_are_real() {
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE seq", &mut catalog).unwrap();
        for sql in [
            "SELECT nextval('seq'::text::regclass)",
            "CREATE TABLE defaults (n bigint DEFAULT nextval('seq'::text::regclass))",
            "CREATE TABLE defaults (n text DEFAULT 'pg_type'::regclass::text)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        }
        let statement = crate::sql::PreparedStatement::prepare(
            crate::sql::parser::parse("SELECT $1::regclass").unwrap(),
            &catalog,
            &[],
        )
        .unwrap();
        assert_eq!(statement.parameter_types(), &[Type::Regclass]);
        let result = run(
            "SELECT 'pg_type'::regclass = 1247::oid, NULL::regclass IS NULL",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            result.rows,
            vec![vec![Value::Bool(true), Value::Bool(true)]]
        );
    }
}
