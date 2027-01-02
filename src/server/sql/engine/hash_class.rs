use super::*;

const HASH_AM: u32 = 405;
const MAX_CLASSES: usize = 128;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    oid: u32,
    family: u32,
    operator_entry: u32,
    // A default base-type class owns a required slot 1 procedure and
    // references a user-defined operator. The seeded classes predate this
    // field and retain their optional slot 2 procedure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_operator: Option<u32>,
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
    pub(super) fn hash_class_for(&self, proc: u32, ty: Type) -> Option<u32> {
        self.hash_classes
            .iter()
            .find(|class| class.input == ty && class.support.is_some_and(|s| s.function == proc))
            .map(|class| class.oid)
    }

    pub(super) fn has_default_hash_class(&self, input: Type) -> bool {
        self.hash_classes
            .iter()
            .any(|d| d.input == input && d.base_operator.is_some())
    }
    pub(super) fn hash_operator_dependency(&self, oid: u32) -> bool {
        self.hash_classes
            .iter()
            .any(|d| d.base_operator == Some(oid))
    }
    pub(super) fn hash_function_dependency(&self, oid: u32) -> bool {
        self.hash_classes
            .iter()
            .any(|d| d.base_operator.is_some() && d.support.is_some_and(|s| s.function == oid))
    }
    fn hash_equality(&self, input: Type, symbol: &str) -> Result<u32> {
        let ty = crate::sql::base::name(input, self.enum_types());
        let (&id, operator) = self
            .routines
            .operators
            .iter()
            .find(|(_, op)| op.name == symbol && op.args == [input, input] && op.code != 0)
            .ok_or_else(|| {
                SqlError::new(
                    "42883",
                    format!("operator does not exist: {ty} {symbol} {ty}"),
                )
            })?;
        if operator.result(&self.routines) != Some(Type::Bool) {
            return Err(SqlError::new(
                "42P17",
                "index search operators must return boolean",
            ));
        }
        Ok(id)
    }
    pub(super) fn has_hash_support(&self, oid: u32, ty: Type) -> bool {
        self.hash_classes.iter().any(|d| {
            d.base_operator.is_none()
                && d.input == ty
                && d.support.is_some_and(|s| s.function == oid)
        })
    }
    pub(super) fn hash_support(&self, op: &str, ty: Type) -> Option<u32> {
        self.hash_classes
            .iter()
            .find(|d| {
                d.base_operator.is_none() && d.name == op && d.schema == "public" && d.input == ty
            })?
            .support
            .map(|s| s.function)
    }
    pub(super) fn create_hash_class(
        &mut self,
        name: RelationName,
        input: Type,
        function: RelationName,
        strategy: Option<String>,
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
        let ty = crate::sql::base::name(input, self.enum_types());
        let base_operator = if let Some(symbol) = strategy {
            if let Some(existing) = self
                .hash_classes
                .iter()
                .find(|d| d.input == input && d.base_operator.is_some())
            {
                return Err(SqlError::new(
                    "42710",
                    format!(
                        "could not make operator class \"{}\" be default for type {ty}",
                        name.name
                    ),
                )
                .detail(format!(
                    "Operator class \"{}\" already is the default.",
                    existing.name
                )));
            }
            if self.enum_types().base.layout(input)? != crate::sql::base::Layout::Int4 {
                return Err(SqlError::new(
                    "0A000",
                    "only int4-layout base types support default hash classes",
                ));
            }
            Some(self.hash_equality(input, &symbol)?)
        } else {
            None
        };
        let (args, result, seed) = if base_operator.is_some() {
            (vec![input], Type::Int4, "")
        } else {
            (vec![input, Type::Int8], Type::Int8, ", bigint")
        };
        let missing = || {
            SqlError::new(
                "42883",
                format!("function {function}({ty}{seed}) does not exist"),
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
                d.schema == function_schema && d.name == function.name && d.types() == args
            })
            .ok_or_else(missing)?;
        if !definition
            .sql
            .as_ref()
            .is_some_and(|sig| !sig.setof && sig.result == result)
        {
            return Err(SqlError::new(
                "42P17",
                if base_operator.is_some() {
                    "hash function 1 must return integer"
                } else {
                    "hash function 2 must return bigint"
                },
            ));
        }
        let mut candidate = self.clone();
        let class = Definition {
            oid: candidate.reserve_relation_oid()?,
            family: candidate.reserve_relation_oid()?,
            operator_entry: candidate.reserve_relation_oid()?,
            base_operator,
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

    // Dropping optional extended support leaves a storable class, but
    // amvalidate requires a hash function for every operator input.
    pub(super) fn hash_class_validity(&self) -> BTreeMap<u32, bool> {
        let mut defaults = BTreeSet::new();
        self.hash_classes
            .iter()
            .map(|class| {
                (
                    class.oid,
                    class.support.is_some() && self.valid_hash_members(class, &mut defaults),
                )
            })
            .collect()
    }

    fn valid_hash_members(&self, class: &Definition, defaults: &mut BTreeSet<u32>) -> bool {
        let signature = class
            .support
            .and_then(|s| self.routines.definitions.get(&s.function)?.sql.as_ref());
        match (class.input, class.base_operator) {
            (Type::Base(id), Some(oid)) => {
                defaults.insert(id)
                    && self.enum_types().base.layout(class.input)
                        == Ok(crate::sql::base::Layout::Int4)
                    && self.routines.operators.get(&oid).is_some_and(|op| {
                        op.args == [class.input, class.input]
                            && op.code != 0
                            && op.result(&self.routines) == Some(Type::Bool)
                    })
                    && signature.is_some_and(|sig| {
                        !sig.setof && sig.result == Type::Int4 && sig.types() == [class.input]
                    })
            }
            (Type::Int4 | Type::Text, None) => {
                class.support.is_none()
                    || signature.is_some_and(|sig| {
                        !sig.setof
                            && sig.result == Type::Int8
                            && sig.types() == [class.input, Type::Int8]
                    })
            }
            _ => false,
        }
    }

    pub(super) fn validate_hash_classes(&self) -> Result<()> {
        if self.hash_classes.len() > MAX_CLASSES {
            return Err(limit("too many hash operator classes"));
        }
        let mut names = BTreeSet::new();
        let mut defaults = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for class in &self.hash_classes {
            if class.name.is_empty()
                || class.name.len() > 63
                || class.name.contains('\0')
                || class.schema == "pg_catalog"
                || self.namespaces.oid(&class.schema) != Some(class.namespace)
                || !names.insert((&class.name, class.namespace))
                || !self.valid_hash_members(class, &mut defaults)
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
                    || self.routines.operators.contains_key(&id)
                    || self.enum_types().base.casts.contains_key(&id)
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
                    Value::Bool(class.base_operator.is_some()),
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
                    oid(class.base_operator.unwrap_or(if class.input == Type::Int4 {
                        96
                    } else {
                        98
                    })),
                    oid(HASH_AM),
                    oid(0),
                ],
                "pg_amproc" => vec![
                    oid(class.support?.oid),
                    family,
                    oid(input),
                    oid(input),
                    Value::Integer(if class.base_operator.is_some() { 1 } else { 2 }),
                    Value::Procedure(class.support?.function),
                ],
                _ => unreachable!(),
            })
        })
        .collect();
    if let Some(g) = &catalog.enum_types().scalar_gin {
        for (id, (label, input, ops)) in g.classes() {
            let ty = oid(input as u32);
            let method = oid(2742);
            let family = oid(id + 1);
            let label = Value::Text(label.into());
            match name {
                "pg_opclass" => rows.push(vec![
                    oid(id),
                    method,
                    label,
                    oid(2200),
                    family,
                    ty,
                    Value::Bool(true),
                    oid(0),
                ]),
                "pg_opfamily" => rows.push(vec![family, method, label, oid(2200)]),
                "pg_amop" => {
                    let key = oid(match input {
                        1043 => 25,
                        650 => 869,
                        _ => input as u32,
                    });
                    for (i, op) in ops.into_iter().enumerate() {
                        rows.push(vec![
                            oid(id + 2 + i as u32),
                            family.clone(),
                            key.clone(),
                            key.clone(),
                            Value::Integer(1 + i as i64),
                            Value::Byte(b's'),
                            oid(op),
                            method.clone(),
                            oid(0),
                        ]);
                    }
                }
                _ => {}
            }
        }
    }
    match name {
        "pg_opfamily" => {
            for &(id, method, label) in operator_data::FAMILIES {
                rows.push(vec![
                    oid(id),
                    oid(method),
                    Value::Text(label.into()),
                    oid(11),
                ]);
            }
        }
        "pg_amop" => {
            for &[id, family, left, right, strategy, operator, method, sort] in
                operator_data::STRATEGIES
            {
                rows.push(vec![
                    oid(id),
                    oid(family),
                    oid(left),
                    oid(right),
                    Value::Integer(strategy.into()),
                    Value::Byte(if sort == 0 { b's' } else { b'o' }),
                    oid(operator),
                    oid(method),
                    oid(sort),
                ]);
            }
        }
        "pg_opclass" => {
            for &(label, default, [id, method, family, input, key]) in operator_data::CLASSES {
                rows.push(vec![
                    oid(id),
                    oid(method),
                    Value::Text(label.into()),
                    oid(11),
                    oid(family),
                    oid(input),
                    Value::Bool(default),
                    oid(key),
                ]);
            }
        }
        "pg_amproc" => {
            for &[id, family, left, right, num, proc] in operator_data::PROCEDURES {
                rows.push(vec![
                    oid(id),
                    oid(family),
                    oid(left),
                    oid(right),
                    Value::Integer(num.into()),
                    Value::Procedure(proc),
                ]);
            }
        }
        _ => {}
    }
    for method in catalog.methods.values() {
        let Some((class, first)) = &method.box_class else {
            continue;
        };
        let family = *first + 1;
        match name {
            "pg_opclass" => rows.push(vec![
                oid(*first),
                oid(method.oid),
                Value::Text(class.clone()),
                oid(2200),
                oid(family),
                oid(603),
                Value::Bool(true),
                oid(0),
            ]),
            "pg_opfamily" => rows.push(vec![
                oid(family),
                oid(method.oid),
                Value::Text(class.clone()),
                oid(2200),
            ]),
            "pg_amop" => {
                for s in operator_data::STRATEGIES
                    .iter()
                    .filter(|s| s[1] == 2593 && s[2] == 603 && s[3] == 603 && s[7] == 0)
                {
                    rows.push(vec![
                        oid(family + s[4]),
                        oid(family),
                        oid(603),
                        oid(603),
                        Value::Integer(s[4].into()),
                        Value::Byte(b's'),
                        oid(s[5]),
                        oid(method.oid),
                        oid(0),
                    ]);
                }
            }
            "pg_amproc" => {
                for (i, p) in operator_data::PROCEDURES
                    .iter()
                    .filter(|p| p[1] == 2593 && p[2] == 603 && p[3] == 603 && p[4] != 8)
                    .enumerate()
                {
                    rows.push(vec![
                        oid(family + 13 + i as u32),
                        oid(family),
                        oid(603),
                        oid(603),
                        Value::Integer(p[4].into()),
                        Value::Procedure(p[5]),
                    ]);
                }
            }
            _ => unreachable!(),
        }
    }
    let mut fields = fields.to_vec();
    if matches!(name, "pg_opclass" | "pg_opfamily") {
        fields.push((
            if name == "pg_opclass" {
                "opcowner"
            } else {
                "opfowner"
            },
            Oid,
        ));
        for row in &mut rows {
            let Value::Integer(id) = row[0] else {
                unreachable!()
            };
            row.push(oid(catalog.namespaces.acls.owner_id(id as u32)));
        }
    }
    column_catalogs::relation(name, &fields, rows)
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
