use super::*;
use crate::sql::discovery::Kind::OidVector;

pub(super) fn columns(catalog: &Catalog, name: &str) -> Option<Vec<Column>> {
    let t = catalog
        .tables
        .values()
        .find(|t| t.index_names().any(|i| i == name))?;
    index_columns(catalog, t, name)
}

pub(super) fn index_columns(catalog: &Catalog, t: &Table, name: &str) -> Option<Vec<Column>> {
    let attrs = if let Some(i) = t.primary_key.as_ref().filter(|i| i.name == name) {
        i.columns.iter().chain(&i.include).map(|x| x + 1).collect()
    } else if let Some(i) = t.unique_indexes.iter().find(|i| i.name == name) {
        i.attributes()
    } else if let Some(i) = t.ordered_indexes.iter().find(|i| i.name.as_ref() == name) {
        i.attributes(t.columns.len()).1
    } else {
        if let Some(index) = t.brin_indexes.iter().find(|i| i.name == name) {
            if let Some(key) = &index.expression {
                return Some(vec![Column {
                    qualifier: None,
                    name: key.name.clone(),
                    ty: Type::Int4,
                }]);
            }
            return index
                .columns()
                .into_iter()
                .map(|i| t.columns.get(i).cloned())
                .collect();
        }
        if let Some(index) = t.gin_indexes.iter().find(|i| i.name == name) {
            return index
                .columns()
                .map(|i| {
                    let mut column = t.columns.get(i)?.clone();
                    if !index.hash
                        && let Type::Array(element) = column.ty
                    {
                        column.ty = element.ty();
                    }
                    Some(column)
                })
                .collect();
        }
        let i = t.gist_indexes.iter().find(|i| i.name == name)?;
        if i.circle_radius.is_some() {
            return Some(vec![
                Column {
                    qualifier: None,
                    name: "circle".into(),
                    ty: Type::Scalar(crate::sql::discovery::Kind::Circle),
                },
                t.columns[i.column].clone(),
            ]);
        }
        if i.range_offset.is_some() {
            return Some(vec![Column {
                qualifier: None,
                name: "int4range".into(),
                ty: Type::Int4Range,
            }]);
        }
        std::iter::once(&i.column)
            .chain(&i.additional)
            .chain(&i.overlap)
            .chain(&i.include)
            .map(|x| x + 1)
            .collect()
    };
    let mut used = BTreeSet::new();
    attrs
        .iter()
        .enumerate()
        .map(|(k, n)| {
            let mut col = if *n == 0
                && let Some((_, _, form)) = t
                    .unique_indexes
                    .iter()
                    .find(|i| i.name == name)
                    .and_then(|i| i.concat_keys.as_deref())
                    .and_then(|keys| keys.iter().find(|(pos, _, _)| *pos == k))
            {
                Column {
                    qualifier: None,
                    name: if *form == crate::sql::parser::ConcatForm::Function {
                        "textcat"
                    } else {
                        "expr"
                    }
                    .into(),
                    ty: Type::Text,
                }
            } else if *n == 0
                && let Some(idx) = t.unique_indexes.iter().find(|idx| idx.name == name)
                && let Some((_, key)) = idx
                    .numeric_keys
                    .as_deref()
                    .and_then(|keys| keys.iter().find(|(pos, _)| *pos == k))
            {
                use crate::sql::parser::NumericKey;
                let (name, ty) = match key {
                    NumericKey::TextC => (t.columns[idx.columns[k]].name.clone(), Type::Text),
                    NumericKey::Constant(_) | NumericKey::Divide(_) | NumericKey::Add(_) => {
                        ("expr".into(), Type::Int4)
                    }
                    NumericKey::Abs => ("abs".into(), t.columns[idx.columns[k]].ty),
                };
                Column {
                    qualifier: None,
                    name,
                    ty,
                }
            } else if *n == 0 {
                let i = t.ordered_indexes.iter().find(|i| i.name.as_ref() == name)?;
                let slot = i.columns[k];
                if slot < t.columns.len() {
                    Column {
                        qualifier: None,
                        name: "lower".into(),
                        ty: Type::Text,
                    }
                } else {
                    let sql = i.expressions.as_ref()?.get(slot - t.columns.len())?;
                    let expr = crate::sql::parser::stored_expression(sql).ok()?;
                    let key = if i.routine.is_some() {
                        bind::bind_with_context(
                            &expr,
                            &t.columns,
                            BindingContext {
                                routines: Some(&catalog.routines),
                                ..Default::default()
                            },
                        )
                        .ok()?
                    } else {
                        index_predicate::key(sql, &t.columns, Some(catalog.enum_types())).ok()?
                    };
                    let name = if let crate::sql::parser::ExprKind::Call(name, ..) = expr.kind {
                        name
                    } else if let crate::sql::parser::ExprKind::RoutineCall(name, ..) = expr.kind {
                        name.name
                    } else {
                        "expr".into()
                    };
                    Column {
                        qualifier: None,
                        name,
                        ty: key.ty,
                    }
                }
            } else {
                t.columns.get(*n - 1)?.clone()
            };
            let base = col.name.clone();
            for k in 1..=attrs.len() {
                if used.insert(col.name.clone()) {
                    return Some(col);
                }
                col.name = format!("{base}{k}");
            }
            None
        })
        .collect()
}

pub(super) fn predicate(t: &Table, name: &str) -> Value {
    let partial = t
        .ordered_indexes
        .iter()
        .find(|i| i.name.as_ref() == name)
        .and_then(|i| i.predicate.as_deref())
        .or_else(|| {
            t.unique_indexes
                .iter()
                .find(|i| i.name == name)
                .and_then(|i| i.predicate.as_deref())
        });
    let expr = partial.map(|s| s.trim().to_owned()).or_else(|| {
        let i = t.gin_indexes.iter().find(|i| i.name == name)?;
        let suffix = i.suffix(&crate::sql::regclass::quote(&t.columns[i.column].name));
        Some(suffix.split_once(" WHERE ")?.1.to_owned())
    });
    expr.map_or(Value::Null, |s| {
        Value::GeneratedExpression(Box::new((s.clone(), s)))
    })
}

fn vector(classes: impl Iterator<Item = Option<i64>>) -> Value {
    classes
        .map(|c| c.map(|n| n.to_string()))
        .collect::<Option<Vec<_>>>()
        .map_or(Value::Null, |v| Value::Scalar(OidVector, v.join(" ")))
}

pub(super) fn bootstrap_collations(rel: u32, key: &[usize]) -> Value {
    vector(key.iter().map(|&num| {
        crate::sql::regclass::bootstrap::ATTRIBUTES
            .iter()
            .find(|a| a.0 == i64::from(rel) && a.4 == num as i64)
            .map(|a| a.9)
    }))
}

pub(super) fn collations(catalog: &Catalog, table: &Table, index: &str, keys: &[usize]) -> Value {
    let expressions = keys
        .contains(&0)
        .then(|| index_columns(catalog, table, index))
        .flatten();
    let unique = table.unique_indexes.iter().find(|idx| idx.name == index);
    vector(keys.iter().enumerate().map(|(i, &num)| {
        if let Some(idx) = unique {
            let has =
                |keys: &Option<Box<[usize]>>| keys.as_deref().is_some_and(|keys| keys.contains(&i));
            if has(&idx.posix_collation) {
                return Some(951);
            }
            if idx.casts_text_c(i) || has(&idx.c_collation) {
                return Some(950);
            }
            if has(&idx.lower_keys) || has(&idx.upper_keys) || has(&idx.md5_keys) {
                return Some(system_catalogs::collation(Type::Text).into());
            }
        }
        let column = if num == 0 {
            expressions.as_ref()?.get(i)?
        } else {
            table.columns.get(num - 1)?
        };
        Some(system_catalogs::collation(column.ty).into())
    }))
}

// B-tree option bits are INDOPTION_DESC and INDOPTION_NULLS_FIRST.
// Included columns have no ordering flags or collation entries.
pub(super) fn options(order: Option<&[crate::sql::parser::IndexOrder]>, keys: usize) -> Value {
    let flags = (0..keys)
        .map(|i| {
            let key = order.and_then(|v| v.get(i)).copied().unwrap_or_default();
            (u8::from(key.descending) | (u8::from(key.nulls_first) << 1)).to_string()
        })
        .collect::<Vec<_>>();
    Value::Scalar(crate::sql::discovery::Kind::Int2Vector, flags.join(" "))
}

pub(super) fn bootstrap(rel: u32, key: &[usize]) -> Value {
    vector(key.iter().map(|&num| {
        let ty = crate::sql::regclass::bootstrap::ATTRIBUTES
            .iter()
            .find(|a| a.0 == i64::from(rel) && a.4 == num as i64)?
            .2;
        btree_class::class_oid(ty as i32, None)
    }))
}

// Default operator classes from PostgreSQL 18.7 pg_opclass.
pub(super) fn classes(catalog: &Catalog, t: &Table, index: &str, attrs: &[usize]) -> Value {
    let expression_columns = attrs
        .contains(&0)
        .then(|| index_columns(catalog, t, index))
        .flatten();
    vector(attrs.iter().enumerate().map(|(k, n)| {
        if t.unique_indexes
            .iter()
            .find(|i| i.name == index)
            .is_some_and(|i| {
                i.pattern_keys
                    .as_deref()
                    .is_some_and(|positions| positions.contains(&k))
            })
        {
            return btree_class::class_oid(25, Some(crate::sql::parser::TextOrder::TextPattern));
        }
        if *n == 0
            && t.gist_indexes
                .iter()
                .any(|i| i.name == index && i.range_offset.is_some())
        {
            return Some(10079);
        }
        let ty = if *n == 0
            && (t.unique_indexes.iter().any(|i| i.name == index)
                || t.ordered_indexes.iter().any(|i| i.name.as_ref() == index)
                || t.brin_indexes.iter().any(|i| i.name == index))
        {
            expression_columns.as_ref()?.get(k)?.ty
        } else {
            t.columns.get(n.checked_sub(1)?)?.ty
        };
        let oid = if matches!(ty, Type::Array(_)) {
            2277
        } else {
            ty.oid()
        };
        if let Some(i) = t.gist_indexes.iter().find(|i| i.name == index) {
            if let Some(id) = i.alias {
                return catalog
                    .methods
                    .values()
                    .find(|m| m.oid == id)?
                    .box_class
                    .as_ref()
                    .map(|(_, oid)| i64::from(*oid));
            }
            return match (i.partitioned, oid) {
                (false, 3614) => Some(10072),
                (false, 3904) => Some(10078),
                (false, 4451) => Some(10082),
                (false, _) if matches!(ty, Type::Range(_)) => Some(10078),
                (true, 3904) => Some(10079),
                (true, 25 | 1043) => Some(10086),
                (true, 603) => Some(10083),
                (true, 604) => Some(10087),
                (false, 604) => Some(10062),
                (false, 718) => Some(10063),
                (true, 600) if i.kd_points => Some(10085),
                (true, 600) => Some(10084),
                (false, 600) => Some(10061),
                (false, 603) => Some(10060),
                _ => None,
            };
        }
        if let Some(i) = t.gin_indexes.iter().find(|i| i.name == index) {
            if let Some(class) = i.class {
                return Some(i64::from(class));
            }
            return match (i.hash, oid) {
                (true, 3906) => Some(10077),
                (true, 4532) => Some(10081),
                (true, 20) => Some(10021),
                (true, 21) => Some(10019),
                (true, 23) => Some(10020),
                (true, 25 | 1043) => Some(10037),
                (false, 2277) => Some(10064),
                (false, 3614) => Some(10073),
                (false, 3802) => Some(10090),
                _ => None,
            };
        }
        if let Some(definition) = t.brin_indexes.iter().find(|i| i.name == index) {
            if let Some(class) = definition.class_oid(k) {
                return Some(class);
            }
            return match oid {
                20 => Some(10098),
                21 => Some(10101),
                23 => Some(10104),
                _ => None,
            };
        }
        let alt = t
            .ordered_indexes
            .iter()
            .find(|i| i.name.as_ref() == index)
            .and_then(|i| i.order.as_ref())
            .and_then(|o| o[k].class);
        btree_class::class_oid(
            if matches!(ty, Type::Range(_)) {
                3831
            } else {
                oid
            },
            alt,
        )
    }))
}

pub(super) fn reject_set_options(
    catalog: &Catalog,
    name: RelationName,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "index")?;
    let key = name.name;
    let Some((owner, _)) = catalog
        .tables
        .iter()
        .find(|(_, t)| t.index_names().any(|n| n == key))
    else {
        if catalog.relation_oids.contains_key(&key) {
            return Err(SqlError::new(
                "42809",
                format!(r#""{key}" is not an index"#),
            ));
        }
        return Err(SqlError::new(
            "42P01",
            format!(r#"relation "{key}" does not exist"#),
        ));
    };
    let kind = if catalog.partitioned(owner) {
        "partitioned indexes"
    } else {
        "indexes"
    };
    Err(SqlError::new(
        "42809",
        format!(r#"ALTER action ALTER COLUMN ... SET cannot be performed on relation "{key}""#),
    )
    .detail(format!("This operation is not supported for {kind}.")))
}

pub(super) fn statistics(
    catalog: &mut Catalog,
    name: RelationName,
    pos: i64,
    target: i64,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "index")?;
    let mut staged = catalog.clone();
    let key = &name.name;
    let Some(t) = staged
        .tables
        .values_mut()
        .find(|t| t.index_names().any(|n| n == key))
    else {
        return Err(SqlError::new(
            "42P01",
            format!("relation \"{key}\" does not exist"),
        ));
    };
    let (keys, attrs, targets) = if let Some(idx) = t
        .ordered_indexes
        .iter_mut()
        .find(|i| i.name.as_ref() == key)
    {
        let (keys, attrs) = idx.attributes(t.columns.len());
        (keys, attrs, &mut idx.statistics)
    } else if let Some(idx) = t.unique_indexes.iter_mut().find(|i| &i.name == key) {
        (idx.columns.len(), idx.attributes(), &mut idx.statistics)
    } else {
        return Err(SqlError::new("0A000", "statistics require btree indexes"));
    };
    if pos < 1 || pos > attrs.len() as i64 {
        return Err(SqlError::new(
            "42703",
            format!("column number {pos} of relation \"{key}\" does not exist"),
        ));
    }
    let k = pos as usize - 1;
    if attrs[k] != 0 {
        let col = &t.columns[attrs[k] - 1].name;
        if k >= keys {
            return Err(SqlError::new(
                "0A000",
                format!("cannot alter statistics on included column \"{col}\" of index \"{key}\""),
            ));
        }
        return Err(SqlError::new(
            "0A000",
            format!(
                "cannot alter statistics on non-expression column \"{col}\" of index \"{key}\""
            ),
        )
        .hint("Alter statistics on table column instead."));
    }
    if !(-1..=10000).contains(&target) {
        return Err(SqlError::new("22023", "statistics target out of range"));
    }
    let stats = targets.get_or_insert_with(Default::default);
    if target < 0 {
        stats.remove(&k);
    } else {
        stats.insert(k, target as i16);
    }
    if stats.is_empty() {
        *targets = None;
    }
    staged.column_catalogs = Default::default();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER INDEX"))
}
