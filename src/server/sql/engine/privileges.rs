use super::*;
mod objects;
mod owned;
mod ranges;
mod roles;
mod tables;
use crate::sql::{
    array::{Array, Dimension, Element},
    regclass,
};
use std::collections::BTreeSet;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Grants {
    select: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    public_select: bool,
    columns: BTreeSet<i16>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Privileges {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    column_only: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    defaults: BTreeSet<(u32, u32, u32)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    table_rights: BTreeMap<u32, Vec<tables::Entry>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    updates: BTreeMap<u32, BTreeSet<u32>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rights: BTreeMap<u32, BTreeSet<u32>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    schema_rights: BTreeMap<u32, BTreeMap<u32, u8>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    schema_owners: BTreeMap<u32, u32>,
    owner: String,
    objects: BTreeMap<u32, Grants>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    roles: BTreeMap<String, roles::Role>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    owners: BTreeMap<u32, u32>,
}

fn acl(items: Vec<String>) -> Value {
    let array = Array {
        element: Element::Text,
        dimensions: vec![Dimension {
            length: items.len(),
            lower: 1,
        }],
        values: items.into_iter().map(Value::Text).collect(),
    };
    Value::Text(crate::sql::array::output(
        &array,
        EvaluationContext::default(),
    ))
}

pub(super) fn valid_acl(text: &str) -> bool {
    let context = EvaluationContext::default();
    crate::sql::array::input(text, Element::Text, false, context).is_ok_and(|array| {
        array.dimensions.len() == 1
            && array.dimensions[0].lower == 1
            && array
                .values
                .iter()
                .all(|item| matches!(item, Value::Text(s) if s.contains('=') && s.contains('/')))
            && crate::sql::array::output(&array, context) == text
    })
}

fn role(name: &str) -> String {
    if name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        name.into()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

pub(super) fn large_object_acl(owner: &str, public: Option<bool>) -> Value {
    let Some(read) = public else {
        return Value::Null;
    };
    let name = role(owner);
    let mut items = vec![format!("{name}=rw/{name}")];
    if read {
        items.push(format!("=r/{name}"));
    }
    acl(items)
}
fn relation_acl(owner: &str, name: Option<&str>, select: bool) -> Value {
    let owner = role(owner);
    let rights = if select { "arwdDxtm" } else { "awdDxtm" };
    let mut items = vec![format!("{owner}={rights}/{owner}")];
    if let Some(name) = name {
        match name {
            "pg_authid" => {}
            regclass::NUMA_VIEW => items.push(format!("pg_read_all_stats=r/{owner}")),
            _ => items.push(format!("=r/{owner}")),
        }
    }
    acl(items)
}

impl Privileges {
    pub(super) fn empty(&self) -> bool {
        self.defaults.is_empty()
            && self.table_rights.is_empty()
            && self.updates.is_empty()
            && self.rights.is_empty()
            && self.schema_rights.is_empty()
            && self.objects.is_empty()
            && self.roles.is_empty()
            && self.schema_owners.is_empty()
            && self.owners.is_empty()
    }
    pub(super) fn bytes(&self) -> usize {
        self.objects
            .values()
            .map(|entry| 256 + entry.columns.len() * 64)
            .sum::<usize>()
            + self.owner.len()
            + self.defaults.len() * 64
            + self.column_only.len() * 64
            + self
                .table_rights
                .values()
                .map(|e| {
                    128 + e
                        .iter()
                        .map(|entry| 64 + entry.columns.len() * 64)
                        .sum::<usize>()
                })
                .sum::<usize>()
            + self
                .roles
                .values()
                .map(|r| {
                    256 + r.search_path.as_ref().map_or(0, String::len)
                        + r.comment.as_ref().map_or(0, String::len)
                        + r.memberships.len() * 96
                        + r.verifier.as_ref().map_or(0, String::len)
                })
                .sum::<usize>()
            + self
                .rights
                .values()
                .chain(self.updates.values())
                .map(|r| 128 + r.len() * 64)
                .sum::<usize>()
            + self
                .schema_rights
                .values()
                .map(|r| 128 + r.len() * 96)
                .sum::<usize>()
            + (self.schema_owners.len() + self.owners.len()) * 96
    }
    pub(super) fn remove(&mut self, oid: u32) {
        self.table_rights.remove(&oid);
        self.column_only.remove(&oid);
        self.updates.remove(&oid);
        self.objects.remove(&oid);
        self.owners.remove(&oid);
    }

    pub(super) fn owner(&self) -> &str {
        if self.owner.is_empty() {
            "postgres"
        } else {
            &self.owner
        }
    }
    pub(super) fn roles_view(&self) -> Table {
        let rows = self
            .auth_rows()
            .into_iter()
            .map(|row| {
                let [
                    oid,
                    name,
                    admin,
                    inherit,
                    create,
                    db,
                    login,
                    replication,
                    bypass,
                    limit,
                    _,
                    until,
                ]: [Value; 12] = row.try_into().expect("auth row");
                let config = match &name {
                    Value::Text(n) => self
                        .roles
                        .get(n)
                        .and_then(|r| r.search_path.as_ref())
                        .map_or(Value::Null, |schema| {
                            Value::Array(Box::new(Array {
                                element: Element::Text,
                                dimensions: vec![Dimension {
                                    lower: 1,
                                    length: 1,
                                }],
                                values: vec![Value::Text(format!("search_path={schema}"))],
                            }))
                        }),
                    _ => Value::Null,
                };
                vec![
                    name,
                    admin,
                    inherit,
                    create,
                    db,
                    login,
                    replication,
                    limit,
                    Value::Text("********".into()),
                    until,
                    bypass,
                    config,
                    oid,
                ]
            })
            .collect();
        column_catalogs::relation(
            "pg_roles",
            &[
                ("rolname", Type::Name),
                ("rolsuper", Type::Bool),
                ("rolinherit", Type::Bool),
                ("rolcreaterole", Type::Bool),
                ("rolcreatedb", Type::Bool),
                ("rolcanlogin", Type::Bool),
                ("rolreplication", Type::Bool),
                ("rolconnlimit", Type::Int4),
                ("rolpassword", Type::Text),
                ("rolvaliduntil", Type::Timestamptz(None)),
                ("rolbypassrls", Type::Bool),
                ("rolconfig", Type::Array(crate::sql::array::Element::Text)),
                ("oid", Type::Oid),
            ],
            rows,
        )
    }

    pub(super) fn authid(&self) -> Table {
        column_catalogs::relation(
            "pg_authid",
            &[
                ("oid", Type::Oid),
                ("rolname", Type::Name),
                ("rolsuper", Type::Bool),
                ("rolinherit", Type::Bool),
                ("rolcreaterole", Type::Bool),
                ("rolcreatedb", Type::Bool),
                ("rolcanlogin", Type::Bool),
                ("rolreplication", Type::Bool),
                ("rolbypassrls", Type::Bool),
                ("rolconnlimit", Type::Int4),
                ("rolpassword", Type::Text),
                ("rolvaliduntil", Type::Timestamptz(None)),
            ],
            self.auth_rows(),
        )
    }

    pub(super) fn initial(&self) -> Table {
        let row = |oid: u32, class: i64, items| {
            vec![
                Value::Integer(oid.into()),
                Value::Integer(class),
                Value::Integer(0),
                Value::Byte(b'i'),
                items,
            ]
        };
        let mut rows = regclass::CATALOGS
            .iter()
            .map(|&(name, oid)| row(oid, 1259, relation_acl(self.owner(), Some(name), true)))
            .collect::<Vec<_>>();
        for (oid, owner) in [(11, role(self.owner())), (2200, "pg_database_owner".into())] {
            rows.push(row(
                oid,
                2615,
                acl(vec![format!("{owner}=UC/{owner}"), format!("=U/{owner}")]),
            ));
        }
        column_catalogs::relation(
            "pg_init_privs",
            &[
                ("objoid", Type::Oid),
                ("classoid", Type::Oid),
                ("objsubid", Type::Int4),
                ("privtype", Type::Char),
                ("initprivs", Type::AclArray),
            ],
            rows,
        )
    }
    pub(super) fn relation(&self, oid: u32) -> Value {
        let name = regclass::catalog_name(oid);
        let select = self.objects.get(&oid).and_then(|g| g.select);
        if let Some(entries) = self
            .table_rights
            .get(&oid)
            .filter(|_| !self.column_only.contains(&oid))
        {
            return self.table_acl(oid, entries);
        }
        if let Some(entries) = self.updates.get(&oid) {
            let owner = role(self.owner());
            let rights = if select == Some(false) {
                "awdDxtm"
            } else {
                "arwdDxtm"
            };
            let mut items = vec![format!("{owner}={rights}/{owner}")];
            if self.objects.get(&oid).is_some_and(|g| g.public_select) {
                items.push(format!("=r/{owner}"));
            }
            for id in entries {
                if let Some((name, _)) = self.roles.iter().find(|(_, r)| r.oid == *id) {
                    items.push(format!("{}=w/{owner}", role(name)));
                }
            }
            return acl(items);
        }
        if self.objects.get(&oid).is_some_and(|g| g.public_select) {
            return relation_acl(self.owner(), Some(""), select.unwrap_or(true));
        }
        if select.is_none() && name.is_none() {
            return Value::Null;
        }
        relation_acl(self.owner(), name, select.unwrap_or(true))
    }
    pub(super) fn column(&self, oid: u32, num: i16) -> Value {
        let mut grants = Vec::new();
        if self
            .objects
            .get(&oid)
            .is_some_and(|g| g.columns.contains(&num))
        {
            let owner = role(self.owner());
            grants.push(format!("{owner}=r/{owner}"));
        }
        let name = |id| {
            self.roles
                .iter()
                .find(|(_, r)| r.oid == id)
                .map_or_else(|| role(self.owner()), |(name, _)| role(name))
        };
        for entry in self
            .table_rights
            .get(&oid)
            .into_iter()
            .flatten()
            .filter(|entry| entry.columns.contains(&num))
        {
            grants.push(format!("{}=r/{}", name(entry.grantee), name(entry.grantor)));
        }
        if grants.is_empty() {
            Value::Null
        } else {
            acl(grants)
        }
    }

    pub(super) fn validate(&self, catalog: &Catalog) -> Result<()> {
        if self.owner.len() > 63
            || self.owner.contains('\0')
            || (self.owner.is_empty() && !self.empty())
        {
            return Err(limit("invalid privilege owner"));
        }
        self.validate_roles(catalog)?;
        self.validate_rights(catalog)?;
        self.validate_table_rights(catalog)?;
        for (&oid, grants) in &self.objects {
            let name = regclass::catalog_name(oid)
                .or_else(|| {
                    catalog
                        .relation_oids
                        .iter()
                        .find(|(_, id)| **id == oid)
                        .map(|(name, _)| name.as_str())
                })
                .ok_or_else(|| limit("invalid privilege relation identity"))?;
            let columns = column_numbers(catalog, name)?;
            if grants
                .columns
                .iter()
                .any(|num| !columns.values().any(|n| n == num))
            {
                return Err(limit("invalid privilege column"));
            }
        }
        Ok(())
    }
}

// Use catalog attribute numbers, even where Squeal exposes a subset of fields.
pub(super) fn attribute_number(name: &str, column: &str, index: usize) -> Result<i16> {
    // The exposed columns in these catalogs omit fields or use a different order.
    let positions: &[i16] = match name {
        "pg_class" => &[
            1, 2, 3, 18, 9, 11, 32, 8, 5, 7, 14, 15, 17, 20, 21, 22, 24, 25, 27, 28, 33, 6, 23, 34,
            19, 4,
        ],
        "pg_attribute" => &[
            1, 2, 3, 4, 5, 7, 6, 12, 13, 15, 16, 17, 20, 22, 10, 21, 11, 19, 18, 9, 8,
        ],
        "pg_database" => &[1, 2, 6, 7, 8],
        "pg_type" => &[
            1, 2, 14, 11, 16, 7, 26, 29, 4, 12, 32, 3, 5, 15, 10, 6, 23, 24, 13, 17, 18, 19, 20,
            21, 22,
        ],
        "pg_range" => &[1, 2, 4, 7, 5, 6, 3],
        "pg_extension" => &[1, 2, 4, 6],
        "pg_opclass" => &[1, 2, 3, 4, 6, 7, 8, 9],
        _ => &[],
    };
    if !positions.is_empty() {
        return positions
            .get(index)
            .copied()
            .ok_or_else(|| limit("unmapped catalog attribute"));
    }
    if name != "pg_proc" {
        return Ok((index + 1) as i16);
    }
    crate::sql::regclass::bootstrap::ATTRIBUTES
        .iter()
        .find(|a| a.0 == 1255 && a.1 == column)
        .and_then(|a| i16::try_from(a.4).ok())
        .ok_or_else(|| limit("unmapped pg_proc attribute"))
}

fn column_numbers(catalog: &Catalog, name: &str) -> Result<BTreeMap<String, i16>> {
    let relation = RelationName::new(None, name.to_owned());
    let table = if matches!(name, "pg_proc" | "pg_authid") || catalog.tables.contains_key(name) {
        super::table(catalog, &relation)?
    } else {
        return Err(SqlError::new(
            "0A000",
            "SELECT grants on this relation are not supported",
        ));
    };
    table
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| name != "pg_proc" || c.name != "tableoid")
        .map(|(i, c)| {
            Ok((
                c.name.clone(),
                attribute_number(name, &c.name, table.physical_slot(i))?,
            ))
        })
        .collect()
}

impl Catalog {
    pub(in crate::sql) fn bootstrap_user(&mut self, user: &str) {
        if self.namespaces.acls.owner.is_empty() {
            self.namespaces.acls.owner = if self.events.empty() {
                user.into()
            } else {
                self.events.owner.clone()
            };
        }
    }

    pub(super) fn grant_select(
        &mut self,
        name: RelationName,
        columns: Vec<String>,
        grant: bool,
        public: bool,
        user: &str,
    ) -> Result<()> {
        if user != self.namespaces.acls.owner() {
            return Err(SqlError::new(
                "0A000",
                "only the bootstrap role can change SELECT privileges",
            ));
        }
        let oid = self.relation_identity(&name)?.oid;
        let available = column_numbers(self, &name.name)?;
        let mut candidate = self.clone();
        candidate.bootstrap_user(user);
        let entry = candidate.namespaces.acls.objects.entry(oid).or_default();
        if public {
            if !columns.is_empty()
                || !self.tables.contains_key(&name.name)
                || self.relation_owner(oid) != 10
            {
                return Err(SqlError::new(
                    "0A000",
                    "PUBLIC grants require a whole bootstrap-owned table",
                ));
            }
            entry.public_select = grant;
            entry.select.get_or_insert(true);
        } else if columns.is_empty() {
            entry.select = Some(grant);
            if !grant {
                entry.columns.clear();
            }
        }
        for column in columns {
            let num = available.get(&column).ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!(
                        "column \"{column}\" of relation \"{}\" does not exist",
                        name.name
                    ),
                )
            })?;
            if grant {
                entry.columns.insert(*num);
            } else {
                entry.columns.remove(num);
            }
        }
        candidate.class_catalog.take();
        candidate.column_catalogs = Default::default();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
}

impl Privileges {
    pub(super) fn catalog(&self, name: &str) -> Result<Table> {
        use Type::{Char, Oid};
        use Value::{Bool as B, Byte as C, Integer as I, Text as S};
        let mut rows = vec![];
        let mut bytes = 0;
        let fields: &[(&str, Type)] = match name {
            "pg_default_acl" => {
                let mut grants = self
                    .defaults
                    .iter()
                    .map(|&(creator, ns, _)| (creator, ns))
                    .collect::<BTreeSet<_>>();
                grants.extend(
                    self.roles
                        .values()
                        .filter(|r| r.revoke_insert)
                        .map(|r| (r.oid, 0)),
                );
                for (i, (role, ns)) in grants.into_iter().enumerate() {
                    column_catalogs::append(
                        &mut rows,
                        &mut bytes,
                        vec![I(16384 + i as i64), I(role.into()), I(ns.into()), C(b'r')],
                    )?;
                }
                &[
                    ("oid", Oid),
                    ("defaclrole", Oid),
                    ("defaclnamespace", Oid),
                    ("defaclobjtype", Char),
                ]
            }
            "pg_db_role_setting" => {
                for role in self.roles.values() {
                    if let Some(path) = &role.search_path {
                        column_catalogs::append(
                            &mut rows,
                            &mut bytes,
                            vec![
                                I(0),
                                I(role.oid.into()),
                                reloptions::array(&[format!("search_path={path}")]),
                            ],
                        )?;
                    }
                }
                &[
                    ("setdatabase", Oid),
                    ("setrole", Oid),
                    ("setconfig", Type::Array(Element::Text)),
                ]
            }
            "pg_auth_members" | "pg_shdescription" => {
                let base = catalog_links::bootstrap(name);
                for row in &base.rows {
                    column_catalogs::append(&mut rows, &mut bytes, row.clone())?;
                }
                for role in self.roles.values() {
                    if name == "pg_auth_members" {
                        for (&id, m) in &role.memberships {
                            let oid = 16384 + rows.len() as i64;
                            column_catalogs::append(
                                &mut rows,
                                &mut bytes,
                                vec![
                                    I(oid),
                                    I(id.into()),
                                    I(role.oid.into()),
                                    I(10),
                                    B(m.admin),
                                    B(m.inherit),
                                    B(m.set),
                                ],
                            )?;
                        }
                    } else if let Some(text) = &role.comment {
                        column_catalogs::append(
                            &mut rows,
                            &mut bytes,
                            vec![I(role.oid.into()), I(1260), S(text.clone())],
                        )?;
                    }
                }
                let mut table = base.clone();
                table.rows = rows.into();
                return Ok(table);
            }
            _ => unreachable!(),
        };
        Ok(column_catalogs::relation(name, fields, rows))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovered_grants_require_valid_owner_relation_and_attribute() {
        let catalog = Catalog::default();
        let mut acls = Privileges::default();
        acls.objects.entry(1255).or_default().columns.insert(26);
        assert!(acls.validate(&catalog).is_err());
        acls.owner = "tester".into();
        acls.validate(&catalog).unwrap();
        acls.objects.entry(1255).or_default().columns.insert(0);
        assert!(acls.validate(&catalog).is_err());
        acls.objects.clear();
        acls.objects.insert(123456, Grants::default());
        assert!(acls.validate(&catalog).is_err());
    }
}
