use super::super::parser::{ExprKind, stored_expression};
use super::super::regclass::{IndexDefinition, IndexDefinitions, IndexKey, quote};
use super::*;
use std::sync::Arc;

pub(super) fn concat_call(
    form: crate::sql::parser::ConcatForm,
    table: &Table,
    left: usize,
    right: usize,
) -> String {
    let left = quote(&table.columns[left].name);
    let right = quote(&table.columns[right].name);
    match form {
        crate::sql::parser::ConcatForm::Function => format!("textcat({left}, {right})"),
        crate::sql::parser::ConcatForm::Operator => format!("({left} || {right})"),
    }
}

pub(super) fn text_call(function: &str, column: &Column) -> IndexKey {
    let name = quote(&column.name);
    if matches!(column.ty, Type::Varchar(_)) {
        IndexKey {
            sql: format!("{function}(({name})::text)"),
            pretty: Some(format!("{function}({name}::text)")),
        }
    } else {
        format!("{function}({name})").into()
    }
}

fn btree_options(
    suffix: &mut String,
    dedup: Option<&crate::sql::parser::BtreeDedup>,
    factor: Option<u8>,
) {
    let opts = index::options(dedup, factor);
    suffix.push_str(&render_options(&opts));
}

pub(super) fn render_options(opts: &[String]) -> String {
    if !opts.is_empty() {
        let rendered = opts
            .iter()
            .map(|item| {
                let (name, value) = item.split_once('=').expect("serialized option");
                if quote(value) == value {
                    item.clone()
                } else {
                    format!("{name}='{value}'")
                }
            })
            .collect::<Vec<_>>();
        format!(" WITH ({})", rendered.join(", "))
    } else {
        String::new()
    }
}

fn integer_literal(value: i64) -> String {
    if value < 0 {
        format!("'{value}'::integer")
    } else {
        value.to_string()
    }
}

// PostgreSQL adds an outer pair of parentheses to non-function index keys.
// Pretty output also omits redundant inner parentheses around casts and NOT.
fn expression_key(sql: &str, columns: &[Column]) -> IndexKey {
    let sql = sql.trim();
    let Ok(mut expr) = stored_expression(sql) else {
        return format!("({sql})").into();
    };
    if let ExprKind::Call(name, args) = &mut expr.kind {
        if let Some(first) = args.first_mut() {
            if let ExprKind::Column(_, key) = &first.kind {
                if columns
                    .iter()
                    .any(|c| c.name == *key && matches!(c.ty, Type::Varchar(_)))
                {
                    first.kind = ExprKind::Cast(Box::new(first.clone()), Type::Text, None, None);
                }
            }
        }
        if let Some(full) = render_list(args, false) {
            let function = quote(name);
            return IndexKey {
                sql: format!("{function}({full})"),
                pretty: render_list(args, true).map(|args| format!("{function}({args})")),
            };
        }
    }
    IndexKey {
        sql: format!(
            "({})",
            render(&expr, false).unwrap_or_else(|| sql.to_owned())
        ),
        pretty: render(&expr, true).map(|text| format!("({text})")),
    }
}

fn render_list(args: &[Expr], pretty: bool) -> Option<String> {
    Some(
        args.iter()
            .map(|arg| render(arg, pretty))
            .collect::<Option<Vec<_>>>()?
            .join(", "),
    )
}

pub(super) fn render(expr: &Expr, pretty: bool) -> Option<String> {
    let child = |e: &Expr| render(e, pretty);
    Some(match &expr.kind {
        ExprKind::Column(None, name) => quote(name),
        ExprKind::Call(name, args) if name == "\0collate_c" && args.len() == 1 => {
            let arg = child(&args[0])?;
            if pretty {
                format!("{arg} COLLATE \"C\"")
            } else {
                format!("({arg} COLLATE \"C\")")
            }
        }
        ExprKind::Cast(inner, Type::Text, ..)
            if matches!(inner.kind, ExprKind::Literal(Value::Integer(_), Type::Int4)) =>
        {
            let arg = child(inner)?;
            if pretty {
                format!("{arg}::text")
            } else {
                format!("({arg})::text")
            }
        }
        ExprKind::Call(name, args) if matches!(name.as_str(), "cardinality" | "length") => {
            format!("{name}({})", render_list(args, pretty)?)
        }
        ExprKind::Literal(Value::Integer(n), Type::Int4) => integer_literal(*n),
        ExprKind::Literal(Value::Text(text), Type::Unknown) => {
            format!("'{}'::text", text.replace(char::from(39), "''"))
        }
        ExprKind::Cast(inner, Type::Text, ..)
            if matches!(inner.kind, ExprKind::Literal(Value::Text(_), _)) =>
        {
            child(inner)?
        }
        ExprKind::Cast(inner, ty @ (Type::Jsonb | Type::Text), ..)
            if matches!(inner.kind, ExprKind::Column(..)) =>
        {
            let name = child(inner)?;
            if pretty {
                format!("{name}::{}", ty.name())
            } else {
                format!("({name})::{}", ty.name())
            }
        }
        ExprKind::Not(inner) if matches!(inner.kind, ExprKind::Column(..)) => {
            let term = format!("NOT {}", child(inner)?);
            if pretty { term } else { format!("({term})") }
        }
        ExprKind::Binary(op, left, right)
            if matches!(
                op.as_str(),
                "and" | "or" | "+" | "||" | "->>" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            let mut a = child(left)?;
            let mut b = child(right)?;
            if pretty {
                if matches!(&left.kind, ExprKind::Binary(..) | ExprKind::ScalarArray(..)) {
                    a = format!("({a})");
                }
                if matches!(
                    &right.kind,
                    ExprKind::Binary(..) | ExprKind::ScalarArray(..)
                ) {
                    b = format!("({b})");
                }
            }
            let text = format!("{a} {} {b}", op.to_ascii_uppercase());
            if pretty { text } else { format!("({text})") }
        }
        ExprKind::Array(args, None) => format!("ARRAY[{}]", render_list(args, pretty)?),
        ExprKind::ScalarArray(op, left, right, all) => {
            let text = format!(
                "{} {op} {} ({})",
                child(left)?,
                if *all { "ALL" } else { "ANY" },
                child(right)?
            );
            if pretty { text } else { format!("({text})") }
        }
        _ => return None,
    })
}

impl Catalog {
    pub(super) fn index_definitions(&self) -> Arc<IndexDefinitions> {
        self.column_catalogs
            .definitions
            .get_or_init(|| Arc::new(self.describe_indexes()))
            .clone()
    }

    fn describe_indexes(&self) -> IndexDefinitions {
        let mut result = IndexDefinitions::default();
        constraint_catalog::definitions(self, &mut result);
        for (name, table) in &self.tables {
            let column = |i: usize| quote(&table.columns[i].name);
            let mut add = |index: &str,
                           method: &'static str,
                           unique: bool,
                           keys: Vec<String>,
                           columns: Vec<IndexKey>,
                           suffix: String| {
                let Some(&oid) = self.relation_oids.get(index) else {
                    return;
                };
                let prefix = format!(
                    "CREATE {}INDEX {} ON {}",
                    if unique { "UNIQUE " } else { "" },
                    quote(index),
                    if self.partitioned(name) { "ONLY " } else { "" }
                );
                let predicate = suffix.split_once(" WHERE ").and_then(|(head, sql)| {
                    let mut expr = stored_expression(sql).ok()?;
                    let ExprKind::Binary(op, left, right) = &mut expr.kind else {
                        return None;
                    };
                    if let ExprKind::Call(name, args) = &mut right.kind
                        && name == "\0collate_c"
                    {
                        if let [arg] = args.as_mut_slice()
                            && let ExprKind::Cast(inner, Type::Text, ..) = &arg.kind
                            && let ExprKind::Column(None, col) = &inner.kind
                            && table
                                .columns
                                .iter()
                                .any(|c| c.name == *col && c.ty == Type::Text)
                        {
                            *arg = inner.as_ref().clone();
                        }
                        return Some((
                            format!("{head} WHERE {}", render(&expr, false)?),
                            format!("{head} WHERE {}", render(&expr, true)?),
                        ));
                    }
                    let ExprKind::Column(None, key) = &left.kind else {
                        return None;
                    };
                    if !table
                        .columns
                        .iter()
                        .any(|c| &c.name == key && c.ty == Type::Text)
                        || !matches!(right.kind, ExprKind::Literal(Value::Text(_), Type::Unknown))
                    {
                        return None;
                    }
                    if op == "!=" {
                        *op = "<>".into()
                    }
                    Some((
                        format!("{head} WHERE {}", render(&expr, false)?),
                        format!("{head} WHERE {}", render(&expr, true)?),
                    ))
                });
                let public_offset =
                    (!suffix.contains(" WHERE ") || predicate.is_some()).then_some(prefix.len());
                let mut pretty_suffix = predicate
                    .as_ref()
                    .map(|(plain, s)| (plain.len(), s.clone()));
                let suffix = predicate.map_or(suffix, |(s, _)| s);
                if columns.iter().any(|key| key.pretty.is_some()) {
                    let formatted = keys
                        .iter()
                        .zip(&columns)
                        .map(|(key, column)| {
                            match (&column.pretty, key.strip_prefix(&column.sql)) {
                                (Some(expr), Some(rest)) => format!("{expr}{rest}"),
                                _ => key.clone(),
                            }
                        })
                        .collect::<Vec<_>>();
                    let tail = pretty_suffix.as_ref().map_or(&suffix, |(_, s)| s);
                    pretty_suffix = Some((
                        keys.join(", ").len() + 2 + suffix.len(),
                        format!("({}){tail}", formatted.join(", ")),
                    ));
                }
                let alias = table
                    .gist_indexes
                    .iter()
                    .find(|i| i.name == index)
                    .and_then(|i| i.alias)
                    .and_then(|id| self.methods.iter().find(|(_, m)| m.oid == id))
                    .map(|(name, _)| quote(name));
                let display = alias.as_deref().unwrap_or(method);
                let sql = format!(
                    "{prefix}public.{} USING {display} ({}){suffix}",
                    quote(name),
                    keys.join(", ")
                );
                let mut properties = crate::sql::index_properties::Properties {
                    method,
                    keys: keys.len(),
                    ..Default::default()
                };
                if method == "btree"
                    && let Some(order) = table.index_order(index)
                {
                    properties.order = order
                        .iter()
                        .map(|o| (o.descending, o.nulls_first))
                        .collect();
                }
                if matches!(method, "gist" | "spgist")
                    && let Some(idx) = table.gist_indexes.iter().find(|i| i.name == index)
                {
                    use crate::sql::discovery::Kind::{Box as BoxType, Circle, Point, Polygon};
                    let ty = table.columns[idx.column].ty;
                    properties.distance = idx.alias.is_none()
                        && matches!(ty, Type::Scalar(Point | Polygon | BoxType | Circle));
                    // Compressed geometry and multiranges cannot reproduce the original key.
                    properties.returnable =
                        !matches!(ty, Type::Scalar(Polygon | Circle) | Type::Int4MultiRange);
                }
                result.bytes += 128
                    + std::mem::size_of_val(&properties)
                    + properties.order.len() * 2
                    + sql.len()
                    + pretty_suffix.as_ref().map_or(0, |(_, s)| s.len())
                    + columns
                        .iter()
                        .map(|s| {
                            s.sql.len()
                                + s.pretty.as_ref().map_or(0, String::len)
                                + std::mem::size_of::<IndexKey>()
                        })
                        .sum::<usize>();
                result.entries.insert(
                    oid,
                    IndexDefinition {
                        properties,
                        sql,
                        columns,
                        public_offset,
                        pretty_suffix,
                    },
                );
            };
            if let Some(pk) = &table.primary_key {
                let keys: Vec<_> = pk.columns.iter().copied().map(column).collect();
                add(
                    &pk.name,
                    "btree",
                    true,
                    keys.clone(),
                    keys.into_iter()
                        .chain(pk.include.iter().copied().map(column))
                        .map(Into::into)
                        .collect(),
                    table_key::include(table, &pk.include),
                );
            }
            for idx in &table.unique_indexes {
                let keys: Vec<IndexKey> = idx
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(i, &c)| {
                        let has = |keys: &Option<Box<[usize]>>| {
                            keys.as_deref().is_some_and(|v| v.contains(&i))
                        };
                        if let Some((_, key)) = idx
                            .numeric_keys
                            .as_deref()
                            .unwrap_or_default()
                            .iter()
                            .find(|(pos, _)| *pos == i)
                        {
                            match key {
                                crate::sql::parser::NumericKey::Constant(n) => {
                                    format!("({n})").into()
                                }
                                crate::sql::parser::NumericKey::TextC => IndexKey {
                                    sql: format!("(({})::text)", column(c)),
                                    pretty: Some(format!("({}::text)", column(c))),
                                },
                                crate::sql::parser::NumericKey::Divide(n) => format!(
                                    "(({} / {}))",
                                    integer_literal(i64::from(*n)),
                                    column(c)
                                )
                                .into(),
                                crate::sql::parser::NumericKey::Abs => {
                                    format!("abs({})", column(c)).into()
                                }
                                crate::sql::parser::NumericKey::Add(n) => {
                                    format!("(({} + {n}))", column(c)).into()
                                }
                            }
                        } else if let Some((_, right, form)) = idx
                            .concat_keys
                            .as_deref()
                            .unwrap_or_default()
                            .iter()
                            .find(|(pos, _, _)| *pos == i)
                        {
                            let expr = concat_call(*form, table, c, *right);
                            if *form == crate::sql::parser::ConcatForm::Function {
                                expr.into()
                            } else {
                                IndexKey {
                                    sql: format!("({expr})"),
                                    pretty: Some(expr),
                                }
                            }
                        } else if has(&idx.upper_keys) {
                            text_call("upper", &table.columns[c])
                        } else if has(&idx.lower_keys) {
                            text_call("lower", &table.columns[c])
                        } else if has(&idx.md5_keys) {
                            text_call("md5", &table.columns[c])
                        } else if has(&idx.date_keys) {
                            IndexKey {
                                sql: format!("(({})::date)", column(c)),
                                pretty: Some(format!("({}::date)", column(c))),
                            }
                        } else if let Some((_, n)) = idx
                            .coalesce_keys
                            .as_deref()
                            .unwrap_or_default()
                            .iter()
                            .find(|(pos, _)| *pos == i)
                        {
                            let literal = integer_literal(i64::from(*n));
                            let fallback = if table.columns[c].ty == Type::Int8 {
                                format!("({literal})::bigint")
                            } else {
                                literal
                            };
                            format!("COALESCE({}, {fallback})", column(c)).into()
                        } else {
                            column(c).into()
                        }
                    })
                    .collect();
                let mut suffix = String::new();
                let mut attrs = keys.clone();
                if !idx.include.is_empty() {
                    let payload = idx.include.iter().copied().map(column).collect::<Vec<_>>();
                    suffix = format!(" INCLUDE ({})", payload.join(", "));
                    attrs.extend(payload.into_iter().map(IndexKey::from));
                }
                if idx.nulls_not_distinct {
                    suffix.push_str(" NULLS NOT DISTINCT");
                }
                btree_options(&mut suffix, idx.dedup.as_deref(), None);
                if let Some(predicate) = &idx.predicate {
                    suffix.push_str(" WHERE ");
                    suffix.push_str(predicate.trim());
                }
                add(
                    &idx.name,
                    "btree",
                    idx.constraint != Some(table_key::Kind::Exclusion),
                    keys.into_iter()
                        .enumerate()
                        .map(|(pos, mut k)| {
                            if idx.casts_text_c(pos)
                                || idx
                                    .c_collation
                                    .as_deref()
                                    .is_some_and(|keys| keys.contains(&pos))
                            {
                                k.sql.push_str(" COLLATE \"C\"");
                            } else if idx
                                .posix_collation
                                .as_deref()
                                .is_some_and(|keys| keys.contains(&pos))
                            {
                                k.sql.push_str(" COLLATE \"POSIX\"");
                            }
                            if idx
                                .pattern_keys
                                .as_deref()
                                .is_some_and(|keys| keys.contains(&pos))
                            {
                                k.sql.push_str(" text_pattern_ops");
                            }
                            if let Some(order) = &idx.order {
                                append_order(&mut k.sql, order[pos]);
                            }
                            k.sql
                        })
                        .collect(),
                    attrs,
                    suffix,
                );
            }
            for idx in &table.ordered_indexes {
                let mut keys = Vec::new();
                let mut columns = Vec::new();
                for (i, &c) in idx.columns.iter().enumerate() {
                    let order = idx.order.as_ref().map(|o| o[i]).unwrap_or_default();
                    let field = if c >= table.columns.len() {
                        expression_key(
                            &idx.expressions.as_ref().unwrap()[c - table.columns.len()],
                            &table.columns,
                        )
                    } else if order.lower {
                        text_call("lower", &table.columns[c])
                    } else {
                        column(c).into()
                    };
                    let mut key = field.sql.clone();
                    columns.push(field);
                    if let Some(class) = order.class {
                        key.push(' ');
                        key.push_str(class.name());
                    }
                    append_order(&mut key, order);
                    keys.push(key);
                }
                let mut suffix = String::new();
                if let Some(include) = &idx.include {
                    let extra: Vec<_> = include.columns.iter().copied().map(column).collect();
                    suffix = format!(" INCLUDE ({})", extra.join(", "));
                    columns.extend(extra.into_iter().map(IndexKey::from));
                }
                btree_options(&mut suffix, idx.dedup.as_deref(), idx.fillfactor);
                if let Some(predicate) = &idx.predicate {
                    suffix.push_str(" WHERE ");
                    suffix.push_str(predicate.trim());
                }
                add(&idx.name, "btree", false, keys, columns, suffix);
            }
            for idx in &table.gist_indexes {
                let mut key = idx.signature_key(0, column(idx.column));
                if !idx.partitioned && table.columns[idx.column].ty == Type::Inet {
                    key.push_str(" inet_ops");
                }
                let (first, description) = if let Some(offset) = idx.range_offset {
                    let sql = format!("int4range({key}, ({key} + {offset}))");
                    let pretty = Some(format!("int4range({key}, {key} + {offset})"));
                    (sql.clone(), IndexKey { sql, pretty })
                } else {
                    let mut first = idx.signature_key(0, column(idx.column));
                    if idx.kd_points {
                        first.push_str(" kd_point_ops");
                    }
                    (first, key.into())
                };
                let mut columns = vec![description];
                let mut keys = vec![first];
                if let Some(r) = idx.circle_radius {
                    let sql = format!(
                        "circle({}, ({})::double precision)",
                        column(idx.column),
                        crate::sql::float8::output::shortest(r.get())
                    );
                    keys.insert(0, sql.clone());
                    columns.insert(0, sql.into());
                }
                for (position, &j) in idx.additional.iter().enumerate() {
                    let key = idx.signature_key(position + 1, column(j));
                    keys.push(key.clone());
                    columns.push(key.into());
                }
                if let Some(j) = idx.overlap {
                    keys.push(column(j));
                    columns.push(column(j).into());
                }
                let mut suffix = String::new();
                if !idx.include.is_empty() {
                    let extra: Vec<_> = idx.include.iter().copied().map(column).collect();
                    suffix = format!(" INCLUDE ({})", extra.join(", "));
                    columns.extend(extra.into_iter().map(IndexKey::from));
                }
                suffix.push_str(&idx.option_suffix());
                add(
                    &idx.name,
                    if idx.partitioned { "spgist" } else { "gist" },
                    false,
                    keys,
                    columns,
                    suffix,
                );
            }
            for idx in &table.brin_indexes {
                add(
                    &idx.name,
                    "brin",
                    false,
                    idx.expression
                        .as_ref()
                        .map_or_else(|| idx.keys(column), |e| vec![e.sql()]),
                    idx.expression.as_ref().map_or_else(
                        || {
                            idx.columns()
                                .into_iter()
                                .map(|i| column(i).into())
                                .collect()
                        },
                        |e| vec![e.sql().into()],
                    ),
                    idx.pages_per_range
                        .map(|p| format!(" WITH (pages_per_range='{p}')"))
                        .unwrap_or_default(),
                );
            }
            for idx in &table.gin_indexes {
                add(
                    &idx.name,
                    if idx.hash { "hash" } else { "gin" },
                    false,
                    idx.columns().map(column).collect(),
                    idx.columns().map(|i| column(i).into()).collect(),
                    idx.suffix(&column(idx.column)),
                );
            }
        }
        result
    }
}

fn append_order(key: &mut String, order: crate::sql::parser::IndexOrder) {
    if order.descending {
        key.push_str(" DESC");
    }
    if order.nulls_first != order.descending {
        key.push_str(if order.nulls_first {
            " NULLS FIRST"
        } else {
            " NULLS LAST"
        });
    }
}
