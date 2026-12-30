use super::*;

const HASH_AM: u32 = 405;
const MAX_CLASSES: usize = 128;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    oid: u32,
    family: u32,
    operator_entry: u32,
    support: Option<Support>,
    namespace: u32,
    schema: String,
    name: String,
    input: Type,
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    oid: u32,
    function: u32,
}

impl Catalog {
    pub(super) fn has_hash_support(&self, oid: u32, ty: Type) -> bool {
        self.hash_classes
            .iter()
            .any(|d| d.input == ty && d.support.is_some_and(|s| s.function == oid))
    }
    pub(super) fn hash_support(&self, op: &str, ty: Type) -> Option<u32> {
        self.hash_classes
            .iter()
            .find(|d| d.name == op && d.schema == "public" && d.input == ty)?
            .support
            .map(|s| s.function)
    }
    pub(super) fn create_hash_class(
        &mut self,
        name: RelationName,
        input: Type,
        function: RelationName,
        path: super::super::SearchPath,
    ) -> Result<()> {
        let schema = self.function_schema(&name, path)?;
        let namespace = self.namespaces.oid(&schema).expect("resolved schema");
        if self
            .hash_classes
            .iter()
            .any(|d| d.namespace == namespace && d.name == name.name)
        {
            return Err(SqlError::new(
                "42710",
                format!(
                    "operator class \"{}\" for access method \"hash\" already exists",
                    name.name
                ),
            ));
        }
        let missing = || {
            SqlError::new(
                "42883",
                format!(
                    "function {function}({}, bigint) does not exist",
                    input.display_name()
                ),
            )
        };
        let function_schema = function
            .schema
            .as_deref()
            .or_else(|| (path == super::super::SearchPath::Public).then_some("public"))
            .ok_or_else(missing)?;
        let (&oid, definition) = self
            .routines
            .definitions
            .iter()
            .find(|(_, d)| {
                d.schema == function_schema
                    && d.name == function.name
                    && d.types() == [input, Type::Int8]
            })
            .ok_or_else(missing)?;
        if !definition
            .sql
            .as_ref()
            .is_some_and(|sig| sig.result == Type::Int8)
        {
            return Err(SqlError::new("42P17", "hash function 2 must return bigint"));
        }
        let mut candidate = self.clone();
        let class = Definition {
            oid: candidate.reserve_relation_oid()?,
            family: candidate.reserve_relation_oid()?,
            operator_entry: candidate.reserve_relation_oid()?,
            support: Some(Support {
                oid: candidate.reserve_relation_oid()?,
                function: oid,
            }),
            namespace,
            schema,
            name: name.name,
            input,
        };
        candidate.hash_classes.push(class);
        candidate.column_catalogs = Default::default();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    // Extended hashing is an optional family support procedure. Dropping
    // its function removes just the pg_amproc member, not the class.
    pub(super) fn remove_hash_support(&mut self, oid: u32) {
        for class in &mut self.hash_classes {
            if class.support.is_some_and(|s| s.function == oid) {
                class.support = None;
                self.column_catalogs = Default::default();
            }
        }
    }

    pub(super) fn validate_hash_classes(&self) -> Result<()> {
        if self.hash_classes.len() > MAX_CLASSES {
            return Err(limit("too many hash operator classes"));
        }
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for class in &self.hash_classes {
            if class.name.is_empty()
                || class.name.len() > 63
                || class.name.contains('\0')
                || class.schema == "pg_catalog"
                || self.namespaces.oid(&class.schema) != Some(class.namespace)
                || !names.insert((&class.name, class.namespace))
                || !matches!(class.input, Type::Int4 | Type::Text)
                || class.support.is_some_and(|support| {
                    !self
                        .routines
                        .definitions
                        .get(&support.function)
                        .is_some_and(|d| {
                            d.sql.as_ref().is_some_and(|s| {
                                s.result == Type::Int8 && s.types() == [class.input, Type::Int8]
                            })
                        })
                })
            {
                return Err(limit(
                    "invalid stored hash operator class or support function",
                ));
            }
            for id in [class.oid, class.family, class.operator_entry]
                .into_iter()
                .chain(class.support.map(|s| s.oid))
            {
                if u64::from(id) < relation_identity::FIRST_USER_OID
                    || !ids.insert(id)
                    || self.routines.definitions.contains_key(&id)
                    || !self.available_user_oid(&id)
                {
                    return Err(limit("invalid stored hash operator class identity"));
                }
            }
        }
        Ok(())
    }
}

fn oid(id: u32) -> Value {
    Value::Integer(id.into())
}

pub(super) fn table(catalog: &Catalog, name: &str) -> Table {
    use Type::{Bool, Char, Int2, Name, Oid, Regproc};
    let fields: &[(&str, Type)] = match name {
        "pg_opclass" => &[
            ("oid", Oid),
            ("opcmethod", Oid),
            ("opcname", Name),
            ("opcnamespace", Oid),
            ("opcfamily", Oid),
            ("opcintype", Oid),
            ("opcdefault", Bool),
            ("opckeytype", Oid),
        ],
        "pg_opfamily" => &[
            ("oid", Oid),
            ("opfmethod", Oid),
            ("opfname", Name),
            ("opfnamespace", Oid),
        ],
        "pg_amop" => &[
            ("oid", Oid),
            ("amopfamily", Oid),
            ("amoplefttype", Oid),
            ("amoprighttype", Oid),
            ("amopstrategy", Int2),
            ("amoppurpose", Char),
            ("amopopr", Oid),
            ("amopmethod", Oid),
            ("amopsortfamily", Oid),
        ],
        "pg_amproc" => &[
            ("oid", Oid),
            ("amprocfamily", Oid),
            ("amproclefttype", Oid),
            ("amprocrighttype", Oid),
            ("amprocnum", Int2),
            ("amproc", Regproc),
        ],
        _ => unreachable!(),
    };
    let mut rows: Vec<_> = catalog
        .hash_classes
        .iter()
        .filter_map(|class| {
            let input = class.input.oid() as u32;
            let family = oid(class.family);
            Some(match name {
                "pg_opclass" => vec![
                    oid(class.oid),
                    oid(HASH_AM),
                    Value::Text(class.name.clone()),
                    oid(class.namespace),
                    family,
                    oid(input),
                    Value::Bool(false),
                    oid(0),
                ],
                "pg_opfamily" => vec![
                    family,
                    oid(HASH_AM),
                    Value::Text(class.name.clone()),
                    oid(class.namespace),
                ],
                "pg_amop" => vec![
                    oid(class.operator_entry),
                    family,
                    oid(input),
                    oid(input),
                    Value::Integer(1),
                    Value::Byte(b's'),
                    oid(if class.input == Type::Int4 { 96 } else { 98 }),
                    oid(HASH_AM),
                    oid(0),
                ],
                "pg_amproc" => vec![
                    oid(class.support?.oid),
                    family,
                    oid(input),
                    oid(input),
                    Value::Integer(2),
                    Value::Procedure(class.support?.function),
                ],
                _ => unreachable!(),
            })
        })
        .collect();
    for (class, label, family, input) in [
        (10077, "range_ops", 3903, 3831),
        (10081, "multirange_ops", 4225, 4537),
    ] {
        match name {
            "pg_opclass" => rows.push(vec![
                oid(class),
                oid(HASH_AM),
                Value::Text(label.into()),
                oid(11),
                oid(family),
                oid(input),
                Value::Bool(true),
                oid(0),
            ]),
            "pg_opfamily" => rows.push(vec![
                oid(family),
                oid(HASH_AM),
                Value::Text(label.into()),
                oid(11),
            ]),
            _ => {}
        }
    }
    btree_class::append(name, &mut rows);
    column_catalogs::relation(name, fields, rows)
}

#[test]
fn stored_support_rejects_cross_type_and_identity_corruption() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE FUNCTION seeded(int4,int8) RETURNS int8 LANGUAGE SQL AS 'SELECT $1 + $2'",
        &mut catalog,
    )
    .unwrap();
    run("CREATE OPERATOR CLASS example FOR TYPE int4 USING hash AS OPERATOR 1 =, FUNCTION 2 seeded(int4,int8)",&mut catalog).unwrap();
    catalog.validate().unwrap();
    let mut bad = catalog.clone();
    bad.hash_classes[0].input = Type::Text;
    assert!(bad.validate().is_err());
    let mut bad = catalog.clone();
    bad.hash_classes[0].family = bad.hash_classes[0].operator_entry;
    assert!(bad.validate().is_err());
    let mut bad = catalog.clone();
    bad.hash_classes[0].support.as_mut().unwrap().function = 1;
    assert!(bad.validate().is_err());
    run("DROP FUNCTION seeded(int4,int8)", &mut catalog).unwrap();
    assert!(catalog.hash_classes[0].support.is_none());
    let restored: Catalog = serde_json::from_value(serde_json::to_value(catalog).unwrap()).unwrap();
    restored.validate().unwrap();
    assert!(restored.hash_classes[0].support.is_none());
}
