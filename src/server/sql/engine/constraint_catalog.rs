use super::*;
use crate::sql::{
    array::{Array, Dimension, Element},
    parser::{DeleteAction, stored_expression_with_types},
    regclass::{IndexDefinitions, IndexKey, quote},
};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    pub(super) oid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
    pub(super) local: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) deferrable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) unvalidated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) no_inherit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) unenforced: bool,
}

enum Constraint<'a> {
    Required(usize),
    Exclusion(&'a gist::Definition),
    Unique(&'a index::Definition, table_key::Kind),
    Check(&'a str),
    Primary(&'a primary_key::Definition),
    Foreign(&'a foreign_key::Definition),
}

impl Table {
    fn constraints(&self) -> impl Iterator<Item = (&str, Constraint<'_>)> {
        self.not_null_names
            .iter()
            .flat_map(|m| m.iter())
            .map(|(&i, n)| (n.as_str(), Constraint::Required(i)))
            .chain(
                self.checks
                    .iter()
                    .map(|(n, s)| (n.as_str(), Constraint::Check(s))),
            )
            .chain(
                self.primary_key
                    .iter()
                    .map(|pk| (pk.name.as_str(), Constraint::Primary(pk))),
            )
            .chain(self.unique_indexes.iter().filter_map(|i| {
                i.constraint
                    .map(|k| (i.name.as_str(), Constraint::Unique(i, k)))
            }))
            .chain(
                self.gist_indexes
                    .iter()
                    .filter(|i| i.exclusion)
                    .map(|i| (i.name.as_str(), Constraint::Exclusion(i))),
            )
            .chain(
                self.foreign_keys
                    .iter()
                    .map(|fk| (fk.name.as_str(), Constraint::Foreign(fk))),
            )
    }
}

impl Table {
    pub(super) fn deferrable(&self, name: &str) -> bool {
        self.constraint_oids
            .get(name)
            .is_some_and(|id| id.deferrable)
    }
}
impl Catalog {
    pub(super) fn refresh_constraints(&mut self, name: &str) -> Result<()> {
        let t = &self.tables[name];
        let mut ids = t.constraint_oids.clone();
        let names = t
            .constraints()
            .map(|(n, _)| n.to_owned())
            .collect::<BTreeSet<_>>();
        ids.retain(|n, _| names.contains(n));
        for n in names {
            if let std::collections::btree_map::Entry::Vacant(entry) = ids.entry(n) {
                entry.insert(Identity {
                    oid: self.reserve_relation_oid()?,
                    comment: None,
                    local: true,
                    deferrable: false,
                    unvalidated: false,
                    no_inherit: false,
                    unenforced: false,
                });
            }
        }
        self.tables
            .get_mut(name)
            .expect("existing table")
            .constraint_oids = ids;
        self.column_catalogs = Default::default();
        self.class_catalog.take();
        self.description_catalog.take();
        Ok(())
    }

    pub(in crate::sql) fn migrate_constraint_oids(&mut self) -> Result<bool> {
        let names = self
            .tables
            .iter()
            .filter(|(_, t)| t.constraint_oids.is_empty() && t.constraints().next().is_some())
            .map(|(n, _)| n.clone())
            .collect::<Vec<_>>();
        for name in &names {
            self.refresh_constraints(name)?;
        }
        if !names.is_empty() {
            self.validate()?;
        }
        Ok(!names.is_empty())
    }

    pub(super) fn validate_constraint_oids(
        &self,
        seen: &mut BTreeSet<u32>,
        next: u64,
    ) -> Result<()> {
        for (_, t) in self.descriptors() {
            // Legacy catalogs acquire their first map after NOT NULL name migration.
            if t.constraint_oids.is_empty() {
                continue;
            }
            if t.constraint_oids.len() != t.constraints().count()
                || t.constraints().any(|(name, k)| {
                    t.constraint_oids.get(name).is_none_or(|id| {
                        id.unenforced && !matches!(k, Constraint::Check(_))
                            || id.unvalidated
                                && (!matches!(k, Constraint::Required(_) | Constraint::Check(_))
                                    || id.unenforced)
                            || id.deferrable
                                && !matches!(
                                    k,
                                    Constraint::Unique(_, table_key::Kind::Unique)
                                        | Constraint::Primary(_)
                                )
                    })
                })
                || t.constraint_oids.values().any(|id| {
                    let oid = id.oid;
                    !(relation_identity::FIRST_USER_OID..next).contains(&u64::from(oid))
                        || !seen.insert(oid)
                })
            {
                return Err(limit("invalid stored constraint identities"));
            }
        }
        Ok(())
    }
}

fn keys(table: Option<&Table>, columns: &[usize]) -> Value {
    if columns.is_empty() {
        return Value::Null;
    }
    Value::Array(Box::new(Array {
        element: Element::Int2,
        dimensions: vec![Dimension {
            lower: 1,
            length: columns.len(),
        }],
        values: columns
            .iter()
            .map(|&i| Value::Integer((table.map_or(i, |t| t.physical_slot(i)) + 1) as i64))
            .collect(),
    }))
}

fn action(action: &DeleteAction) -> (u8, &'static str) {
    match action {
        DeleteAction::Cascade => (b'c', " ON DELETE CASCADE"),
        DeleteAction::SetNull => (b'n', " ON DELETE SET NULL"),
        DeleteAction::NoAction => (b'a', ""),
    }
}

fn operator(op: &str, left: Type, right: Type) -> Result<Value> {
    let oid = |ty: Type| match ty {
        Type::Varchar(_) => 25,
        Type::Enum(_) => 3500,
        Type::Int4Range | Type::Range(_) => 3831,
        _ => ty.oid() as u32,
    };
    operator_data::OPERATORS
        .iter()
        .find_map(|o| {
            (o.1 == op && o.4[0] == oid(left) && o.4[1] == oid(right))
                .then_some(Value::Integer(o.0.into()))
        })
        .ok_or_else(|| SqlError::new("0A000", "constraint operator is unavailable"))
}

fn op_array(values: Vec<Value>) -> Value {
    Value::Array(Box::new(Array {
        element: Element::Oid,
        dimensions: vec![Dimension {
            lower: 1,
            length: values.len(),
        }],
        values,
    }))
}

pub(super) fn table(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for p in crate::sql::regclass::bootstrap::PRIMARY {
        use Value::{Bool as B, Byte as C, Integer as I};
        let cols: Vec<_> = p.key.iter().map(|i| i - 1).collect();
        column_catalogs::append(
            &mut rows,
            &mut bytes,
            vec![
                I(p.oid.into()),
                Value::Text(p.name.into()),
                I(11),
                C(b'p'),
                B(false),
                B(false),
                B(true),
                B(true),
                I(p.rel.into()),
                I(0),
                I(p.index.into()),
                I(0),
                I(0),
                C(b' '),
                C(b' '),
                C(b' '),
                B(true),
                I(0),
                B(true),
                B(false),
                keys(None, &cols),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
            ],
        )?;
    }
    for (name, t) in catalog.descriptors() {
        let Some(&relid) = catalog.relation_oids.get(name) else {
            return Err(limit("missing constraint relation identity"));
        };
        for (label, kind) in t.constraints() {
            let local_keys = |cols: &[usize]| keys(Some(t), cols);
            let &Identity {
                oid,
                local,
                no_inherit,
                unenforced,
                unvalidated,
                deferrable,
                ..
            } = t
                .constraint_oids
                .get(label)
                .ok_or_else(|| limit("missing constraint OID"))?;
            let mut index = 0;
            let mut deferred = false;
            let mut inherited = 0;
            let mut parent = 0;
            let mut target = Value::Null;
            let mut ops = [Value::Null, Value::Null, Value::Null, Value::Null];
            let mut delete = b' ';
            let (code, key) = match kind {
                Constraint::Required(i) => {
                    for p in &t.parents {
                        let parent = &catalog.tables[p];
                        if parent.not_null.iter().any(|&j| {
                            parent.columns[j].name == t.columns[i].name
                                && parent.inherited_requirement(j)
                        }) {
                            inherited += 1;
                        }
                    }
                    (b'n', local_keys(&[i]))
                }
                Constraint::Check(sql) => {
                    for parent in &t.parents {
                        if catalog.tables.get(parent).is_some_and(|p| {
                            p.checks.contains_key(label)
                                && p.constraint_oids
                                    .get(label)
                                    .is_some_and(|id| !id.no_inherit)
                        }) {
                            inherited += 1;
                        }
                    }
                    let columns = checks::referenced_columns(sql, catalog)?
                        .into_iter()
                        .map(|name| {
                            t.columns
                                .iter()
                                .position(|column| column.name == name)
                                .ok_or_else(|| limit("invalid CHECK column"))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    (b'c', local_keys(&columns))
                }
                Constraint::Unique(idx, k) => {
                    index = catalog.relation_oids[label];
                    if k == table_key::Kind::Exclusion {
                        ops[3] = op_array(
                            idx.columns
                                .iter()
                                .map(|&col| {
                                    let ty = t.columns[col].ty;
                                    operator("=", ty, ty)
                                })
                                .collect::<Result<_>>()?,
                        );
                    }
                    (
                        if k == table_key::Kind::Exclusion {
                            b'x'
                        } else {
                            b'u'
                        },
                        local_keys(&idx.columns),
                    )
                }
                Constraint::Exclusion(idx) => {
                    let ty = t.columns[idx.column].ty;
                    ops[3] = if let Some(j) = idx.overlap {
                        let overlap = t.columns[j].ty;
                        op_array(vec![
                            operator("=", ty, ty)?,
                            operator("&&", overlap, overlap)?,
                        ])
                    } else {
                        op_array(vec![operator("&&", ty, ty)?])
                    };
                    index = catalog.relation_oids[label];
                    (
                        b'x',
                        if let Some(j) = idx.overlap {
                            local_keys(&[idx.column, j])
                        } else {
                            local_keys(&[idx.column])
                        },
                    )
                }
                Constraint::Primary(pk) => {
                    index = catalog.relation_oids[label];
                    deferred = pk.deferred;
                    (b'p', local_keys(&pk.columns))
                }
                Constraint::Foreign(fk) => {
                    let child = t.columns[fk.column].ty;
                    let parent_table = catalog
                        .tables
                        .iter()
                        .find(|(n, _)| catalog.relation_oids.get(*n) == Some(&fk.parent))
                        .ok_or_else(|| limit("invalid foreign key parent"))?
                        .1;
                    let referenced = parent_table.columns[fk.parent_column].ty;
                    for (slot, (a, b)) in ops.iter_mut().zip([
                        (referenced, child),
                        (referenced, referenced),
                        (child, child),
                    ]) {
                        *slot = op_array(vec![operator("=", a, b)?]);
                    }
                    parent = fk.parent;
                    index = fk.key;
                    let parent_table = catalog
                        .relation_oids
                        .iter()
                        .find(|(_, id)| **id == parent)
                        .and_then(|(name, _)| catalog.tables.get(name))
                        .ok_or_else(|| limit("missing referenced table"))?;
                    target = keys(Some(parent_table), &[fk.parent_column]);
                    delete = action(&fk.on_delete).0;
                    (b'f', local_keys(&[fk.column]))
                }
            };
            let foreign = parent != 0;
            let [pf, pp, ff, excl] = ops;
            use Value::{Bool as B, Byte as C, Integer as I};
            column_catalogs::append(
                &mut rows,
                &mut bytes,
                vec![
                    I(oid.into()),
                    Value::Text(label.into()),
                    I(2200),
                    C(code),
                    B(deferred || deferrable),
                    B(deferred),
                    B(!unenforced),
                    B(!unvalidated && !unenforced),
                    I(relid.into()),
                    I(0),
                    I(index.into()),
                    I(0),
                    I(parent.into()),
                    C(if foreign { b'a' } else { b' ' }),
                    C(delete),
                    C(if foreign { b's' } else { b' ' }),
                    B(local),
                    I(inherited),
                    B(no_inherit || matches!(code, b'p' | b'f' | b'x')),
                    B(false),
                    key,
                    target,
                    pf,
                    pp,
                    ff,
                    excl,
                ],
            )?;
        }
    }
    use Type::{Array, Bool, Char, Int2, Name, Oid};
    Ok(column_catalogs::relation(
        "pg_constraint",
        &[
            ("oid", Oid),
            ("conname", Name),
            ("connamespace", Oid),
            ("contype", Char),
            ("condeferrable", Bool),
            ("condeferred", Bool),
            ("conenforced", Bool),
            ("convalidated", Bool),
            ("conrelid", Oid),
            ("contypid", Oid),
            ("conindid", Oid),
            ("conparentid", Oid),
            ("confrelid", Oid),
            ("confupdtype", Char),
            ("confdeltype", Char),
            ("confmatchtype", Char),
            ("conislocal", Bool),
            ("coninhcount", Int2),
            ("connoinherit", Bool),
            ("conperiod", Bool),
            ("conkey", Array(Element::Int2)),
            ("confkey", Array(Element::Int2)),
            ("conpfeqop", Array(Element::Oid)),
            ("conppeqop", Array(Element::Oid)),
            ("conffeqop", Array(Element::Oid)),
            ("conexclop", Array(Element::Oid)),
        ],
        rows,
    ))
}

// Comparison operators on varchar resolve to the text overload. Stored
// expressions keep the original SQL, so recover its implicit relabel here.
fn comparison_casts(expr: &mut Expr, table: &Table) {
    use crate::sql::parser::ExprKind;
    if let ExprKind::Binary(op, left, right) = &mut expr.kind {
        if matches!(op.as_str(), "and" | "or") {
            comparison_casts(left, table);
            comparison_casts(right, table);
        } else if matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=") {
            for operand in [left, right] {
                if let ExprKind::Column(_, name) = &operand.kind
                    && table
                        .columns
                        .iter()
                        .any(|c| c.name == *name && matches!(c.ty, Type::Varchar(_)))
                {
                    operand.kind = ExprKind::Cast(operand.clone(), Type::Text, None, None);
                }
            }
        }
    }
}

fn definition(catalog: &Catalog, t: &Table, kind: Constraint) -> Result<IndexKey> {
    let column = |i: usize| quote(&t.columns[i].name);
    Ok(match kind {
        Constraint::Unique(idx, k) => {
            let excl = k == table_key::Kind::Exclusion;
            let prefix = if excl {
                "EXCLUDE USING btree"
            } else {
                "UNIQUE"
            };
            let keys = idx
                .columns
                .iter()
                .map(|&i| {
                    if excl {
                        format!("{} WITH =", column(i))
                    } else {
                        column(i)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{prefix} ({keys}){}", table_key::include(t, &idx.include)).into()
        }
        Constraint::Required(i) => format!("NOT NULL {}", column(i)).into(),
        Constraint::Exclusion(idx) => {
            let mut sql = if let Some(j) = idx.overlap {
                format!(
                    "EXCLUDE USING gist ({} WITH =, {} WITH &&)",
                    column(idx.column),
                    column(j)
                )
            } else {
                format!("EXCLUDE USING gist ({} WITH &&)", column(idx.column))
            };
            if !idx.include.is_empty() {
                let names = idx
                    .include
                    .iter()
                    .copied()
                    .map(column)
                    .collect::<Vec<_>>()
                    .join(", ");
                sql.push_str(&format!(" INCLUDE ({names})"));
            }
            sql.into()
        }
        Constraint::Primary(pk) => {
            let names = pk
                .columns
                .iter()
                .map(|&i| column(i))
                .collect::<Vec<_>>()
                .join(", ");
            let suffix = if pk.deferred {
                " DEFERRABLE INITIALLY DEFERRED"
            } else {
                ""
            };
            format!(
                "PRIMARY KEY ({names}){}{suffix}",
                table_key::include(t, &pk.include)
            )
            .into()
        }
        Constraint::Foreign(fk) => {
            let (name, p) = catalog
                .tables
                .iter()
                .find(|(n, _)| catalog.relation_oids.get(*n) == Some(&fk.parent))
                .ok_or_else(|| limit("invalid foreign key parent"))?;
            format!(
                "FOREIGN KEY ({}) REFERENCES {}({}){}",
                column(fk.column),
                quote(name),
                quote(&p.columns[fk.parent_column].name),
                action(&fk.on_delete).1
            )
            .into()
        }
        Constraint::Check(sql) => {
            let mut expr = stored_expression_with_types(sql, Some(catalog.enum_types()))?;
            comparison_casts(&mut expr, t);
            let render = |pretty| {
                index_definition::render(&expr, pretty)
                    .map(|s| format!("CHECK ({s})"))
                    .ok_or_else(|| SqlError::new("0A000", "unsupported CHECK definition rendering"))
            };
            IndexKey {
                sql: render(false)?,
                pretty: Some(render(true)?),
            }
        }
    })
}

pub(super) fn definitions(catalog: &Catalog, out: &mut IndexDefinitions) {
    for (_, t) in catalog.descriptors() {
        for (label, kind) in t.constraints() {
            if let Some(&Identity {
                oid,
                unenforced,
                unvalidated,
                ..
            }) = t.constraint_oids.get(label)
            {
                let skip = unvalidated && matches!(kind, Constraint::Check(_));
                let mut key = definition(catalog, t, kind);
                if t.constraint_oids[label].no_inherit
                    && let Ok(key) = &mut key
                {
                    key.sql.push_str(" NO INHERIT");
                    if let Some(pretty) = &mut key.pretty {
                        pretty.push_str(" NO INHERIT")
                    }
                }
                if (unenforced || skip)
                    && let Ok(key) = &mut key
                {
                    let suffix = if skip { " NOT VALID" } else { " NOT ENFORCED" };
                    key.sql.push_str(suffix);
                    if let Some(pretty) = &mut key.pretty {
                        pretty.push_str(suffix);
                    }
                }
                if t.deferrable(label) {
                    if let Ok(key) = &mut key {
                        key.sql.push_str(" DEFERRABLE");
                    }
                }
                out.bytes += 192
                    + key.as_ref().map_or(0, |k| {
                        k.sql.len() + k.pretty.as_ref().map_or(0, String::len)
                    });
                out.constraints.insert(oid, key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_missing_maps_and_reject_invalid_ids() {
        let mut catalog = Catalog::default();
        crate::sql::run(
            "CREATE TABLE required (a int NOT NULL, b int NOT NULL)",
            &mut catalog,
        )
        .unwrap();
        let old = catalog.tables.get_mut("required").unwrap();
        old.constraint_oids.clear();
        assert!(catalog.migrate_constraint_oids().unwrap());
        assert!(!catalog.migrate_constraint_oids().unwrap());
        let first = catalog.tables["required"].constraint_oids["required_a_not_null"].oid;
        for oid in [0, first, catalog.relation_oids["required"], u32::MAX] {
            let mut invalid = catalog.clone();
            invalid
                .tables
                .get_mut("required")
                .unwrap()
                .constraint_oids
                .get_mut("required_b_not_null")
                .unwrap()
                .oid = oid;
            assert!(invalid.validate().is_err());
        }
    }
}
