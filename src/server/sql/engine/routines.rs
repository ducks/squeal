mod procedure_fields;
use super::*;
use crate::sql::parser::RoutineKind;

use super::super::routines::conflicts_with_public_function;

// pg_language.dat plus the PL/pgSQL extension installed by 18.7 initdb.
const INTERNAL_LANGUAGE: i64 = 12;
const C_LANGUAGE: i64 = 13;
const SQL_LANGUAGE: i64 = 14;
const PLPGSQL_LANGUAGE: i64 = 12777;

fn routine_language(definition: &super::super::routines::Definition) -> i64 {
    match &definition.sql {
        Some(sig) if sig.internal => INTERNAL_LANGUAGE,
        Some(sig) if sig.module.is_some() => C_LANGUAGE,
        Some(sig) if !sig.plpgsql => SQL_LANGUAGE,
        _ => PLPGSQL_LANGUAGE,
    }
}

type BuiltinSignature = (u32, &'static str, Type, &'static [Type], u8);
pub(in crate::sql) fn builtin_signatures() -> &'static [BuiltinSignature] {
    use Type::{
        AnyArray, AnyEnum, Bool, Float4, Float8, Int2, Int4, Int8, Numeric, Oid, PgNodeTree,
        Record, Regclass, Text,
    };
    // Keep the SQL name tied to the executable inventory, including overloads.
    &[
        (1598, "drandom", Float8, &[], b'v'),
        (1599, "setseed", Type::Void, &[Float8], b'v'),
        (6212, "drandom_normal", Float8, &[Float8, Float8], b'v'),
        (6339, "int4random", Int4, &[Int4, Int4], b'v'),
        (6340, "int8random", Int8, &[Int8, Int8], b'v'),
        (6341, "numeric_random", Numeric, &[Numeric, Numeric], b'v'),
        (1610, "dpi", Float8, &[], b'i'),
        (1394, "float4abs", Float4, &[Float4], b'i'),
        (1395, "float8abs", Float8, &[Float8], b'i'),
        (1396, "int8abs", Int8, &[Int8], b'i'),
        (6330, "to_bin32", Text, &[Int4], b'i'),
        (6331, "to_bin64", Text, &[Int8], b'i'),
        (6332, "to_oct32", Text, &[Int4], b'i'),
        (6333, "to_oct64", Text, &[Int8], b'i'),
        (2089, "to_hex32", Text, &[Int4], b'i'),
        (2090, "to_hex64", Text, &[Int8], b'i'),
        (1397, "int4abs", Int4, &[Int4], b'i'),
        (1398, "int2abs", Int2, &[Int2], b'i'),
        (1705, "numeric_abs", Numeric, &[Numeric], b'i'),
        (1620, "ascii", Int4, &[Text], b'i'),
        (1597, "PG_encoding_to_char", Type::Name, &[Int4], b's'),
        (
            1813,
            "pg_convert",
            Type::Bytea,
            &[Type::Bytea, Type::Name, Type::Name],
            b's',
        ),
        (6198, "unistr", Text, &[Text], b'i'),
        (878, "translate", Text, &[Text, Text, Text], b'i'),
        (873, "lpad", Text, &[Text, Int4, Text], b'i'),
        (874, "rpad", Text, &[Text, Int4, Text], b'i'),
        (879, "", Text, &[Text, Int4], b'i'),
        (880, "", Text, &[Text, Int4], b'i'),
        (868, "textpos", Int4, &[Text, Text], b'i'),
        (2088, "split_part", Text, &[Text, Text, Int4], b'i'),
        (60, "booleq", Bool, &[Bool, Bool], b'i'),
        (84, "boolne", Bool, &[Bool, Bool], b'i'),
        (6210, "pg_input_is_valid", Bool, &[Text, Text], b's'),
        (6211, "pg_input_error_info", Record, &[Text, Text], b's'),
        (1716, "pg_get_expr", Text, &[PgNodeTree, Oid], b's'),
        (
            2509,
            "pg_get_expr_ext",
            Text,
            &[PgNodeTree, Oid, Bool],
            b's',
        ),
        (6121, "pg_relation_is_publishable", Bool, &[Regclass], b's'),
        (2331, "array_unnest", Type::AnyElement, &[AnyArray], b'i'),
        (747, "array_dims", Text, &[AnyArray], b'i'),
        (2091, "array_lower", Int4, &[AnyArray, Int4], b'i'),
        (2092, "array_upper", Int4, &[AnyArray, Int4], b'i'),
        (338, "amvalidate", Bool, &[Oid], b'v'),
        (636, "pg_indexam_has_property", Bool, &[Oid, Text], b's'),
        (637, "pg_index_has_property", Bool, &[Regclass, Text], b's'),
        (
            638,
            "pg_index_column_has_property",
            Bool,
            &[Regclass, Int4, Text],
            b's',
        ),
        (2079, "pg_table_is_visible", Bool, &[Oid], b's'),
        (2080, "pg_type_is_visible", Bool, &[Oid], b's'),
        (2081, "pg_function_is_visible", Bool, &[Oid], b's'),
        (2162, "pg_get_function_arguments", Text, &[Oid], b's'),
        (2165, "pg_get_function_result", Text, &[Oid], b's'),
        (2098, "pg_get_functiondef", Text, &[Oid], b's'),
        (3423, "pg_partition_tree", Record, &[Regclass], b'v'),
        (3352, "pg_get_partkeydef", Text, &[Oid], b's'),
        (3424, "pg_partition_root", Regclass, &[Regclass], b's'),
        (3425, "pg_partition_ancestors", Regclass, &[Regclass], b'v'),
        (3528, "enum_first", AnyEnum, &[AnyEnum], b's'),
        (3529, "enum_last", AnyEnum, &[AnyEnum], b's'),
        (
            3530,
            "enum_range_bounds",
            AnyArray,
            &[AnyEnum, AnyEnum],
            b's',
        ),
        (3531, "enum_range_all", AnyArray, &[AnyEnum], b's'),
    ]
}
fn builtin_rows() -> impl Iterator<Item = Vec<Value>> {
    use super::super::functions::{Function, name_for_oid};
    builtin_signatures()
        .iter()
        .map(|&(oid, src, result, args, volatility)| {
            let name = name_for_oid(oid).expect("registered builtin procedure");
            vec![
                Value::Integer(oid.into()),
                Value::Text(name.into()),
                Value::Integer(11),
                Value::Integer(result.oid().into()),
                Value::Integer(args.len() as i64),
                Value::Text(src.into()),
                Value::Byte(volatility),
                Value::Bool(!matches!(oid, 3528..=3531)),
                Value::Bool(false),
                Value::Byte(if matches!(oid, 1598 | 1599 | 6212 | 6339..=6341) {
                    b'r'
                } else {
                    b's'
                }),
                Value::Byte(b'f'),
                Value::Bool(
                    oid == 2331
                        || oid == Function::PartitionAncestors as u32
                        || oid == Function::PartitionTree as u32,
                ),
                Value::Bool(matches!(oid, 60 | 84)),
                Value::Scalar(
                    super::super::discovery::Kind::OidVector,
                    args.iter()
                        .map(|ty| ty.oid().to_string())
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                // Two-argument lpad and rpad are SQL wrappers in pg_proc.dat.
                Value::Integer(match oid {
                    879 | 880 => SQL_LANGUAGE,
                    _ => INTERNAL_LANGUAGE,
                }),
            ]
        })
}

// domain_in also checks NULL inputs.
// Their SQL return type can differ from the concrete type accepted by a cast.
fn input_row(
    oid: u32,
    name: &str,
    namespace: i64,
    result: u32,
    nargs: i64,
    volatility: u8,
) -> Vec<Value> {
    vec![
        Value::Integer(oid.into()),
        Value::Text(name.into()),
        Value::Integer(namespace),
        Value::Integer(result.into()),
        Value::Integer(nargs),
        // Legacy txid_snapshot_in shares the pg_snapshot implementation.
        Value::Text(if oid == 2939 { "pg_snapshot_in" } else { name }.into()),
        Value::Byte(volatility),
        Value::Bool(oid != super::super::functions::Function::DomainIn as u32),
        Value::Bool(false),
        Value::Byte(b's'),
        Value::Byte(b'f'),
        Value::Bool(false),
        Value::Bool(false),
        Value::Scalar(
            super::super::discovery::Kind::OidVector,
            ["2275", "26", "23"][..nargs as usize].join(" "),
        ),
        // Extension input functions are implemented in C.
        Value::Integer(if namespace == 11 {
            INTERNAL_LANGUAGE
        } else {
            C_LANGUAGE
        }),
    ]
}

fn input_rows(catalog: &Catalog) -> Vec<Vec<Value>> {
    use super::super::{
        functions::{self, Function},
        vector_catalog::Kind,
    };
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for (ty, input) in functions::input_functions().chain([(Type::AnyEnum, Function::EnumIn)]) {
        let oid = input as u32;
        if !seen.insert(oid) {
            continue;
        }
        let (result, nargs, volatility) = match input {
            Function::ArrayIn => (Type::AnyArray, 3, b's'),
            Function::RangeIn | Function::AnyRangeIn => (Type::AnyRange, 3, b's'),
            Function::DomainIn => (Type::Any, 3, b's'),
            Function::EnumIn => (Type::AnyEnum, 2, b's'),
            Function::XmlIn
            | Function::MoneyIn
            | Function::RegprocIn
            | Function::RegclassIn
            | Function::RegnamespaceIn
            | Function::RegoperIn
            | Function::RegoperatorIn
            | Function::RegprocedureIn
            | Function::RegroleIn
            | Function::RegdictionaryIn
            | Function::RegconfigIn
            | Function::RegcollationIn
            | Function::RegtypeIn
            | Function::AclitemIn
            | Function::DateIn => (ty, 1, b's'),
            Function::TimeIn
            | Function::TimetzIn
            | Function::IntervalIn
            | Function::TimestampIn
            | Function::TimestamptzIn => (ty, 3, b's'),
            Function::BpcharIn
            | Function::VarcharIn
            | Function::NumericIn
            | Function::BitIn
            | Function::VarbitIn => (ty, 3, b'i'),
            _ => (ty, 1, b'i'),
        };
        let name = functions::name_for_oid(oid).expect("registered input");
        rows.push(input_row(
            oid,
            name,
            11,
            result.oid() as u32,
            nargs,
            volatility,
        ));
    }
    let registry = catalog.enum_types();
    if let Some(hstore) = &registry.hstore {
        rows.push(input_row(
            hstore.functions["hstore_in"],
            "hstore_in",
            2200,
            hstore.type_oid,
            1,
            b'i',
        ));
    }
    for (kind, name) in [(Kind::Dense, "vector_in"), (Kind::Half, "halfvec_in")] {
        if let (Some(oid), Some(result)) = (
            registry.vector.input_oid(kind),
            registry.vector.type_oid(kind),
        ) {
            rows.push(input_row(oid, name, 2200, result, 3, b'i'));
        }
    }
    rows
}

impl Catalog {
    pub(in super::super) fn routine_registry(&self) -> &super::super::routines::Registry {
        &self.routines
    }
    fn routine_namespace(&self, schema: &str) -> Option<u32> {
        if schema == "pg_temp" {
            self.temp_namespace()
        } else {
            self.namespaces.oid(schema)
        }
    }

    pub(in super::super) fn function_schema(
        &self,
        name: &RelationName,
        path: super::super::SearchPath,
    ) -> Result<String> {
        let schema = match &name.schema {
            Some(schema) => schema.clone(),
            None if path == super::super::SearchPath::Public => "public".into(),
            None => {
                return Err(SqlError::new(
                    "3F000",
                    "no schema has been selected to create in",
                ));
            }
        };
        if self.routine_namespace(&schema).is_none() {
            return Err(SqlError::new(
                "3F000",
                format!("schema \"{schema}\" does not exist"),
            ));
        }
        if schema == "pg_catalog" {
            return Err(SqlError::new(
                "0A000",
                "functions in pg_catalog are not supported",
            ));
        }
        Ok(schema)
    }

    pub(in super::super) fn function_oid(
        &self,
        schema: &str,
        name: &str,
        types: &[Type],
    ) -> Option<u32> {
        self.routines.resolve_signature(schema, name, types)
    }

    pub(super) fn available_user_oid(&self, oid: &u32) -> bool {
        let registry = self.enum_types();
        !(u64::from(*oid) >= self.next_relation_oid.unwrap_or(0)
            || self.relation_oids.values().any(|id| id == oid)
            || registry.definitions.contains_key(oid)
            || registry.base.row_types.values().any(|(_, id)| id == oid)
            || registry
                .hstore
                .as_ref()
                .is_some_and(|r| r.ids().any(|id| id == *oid))
            || registry
                .pg_trgm
                .as_ref()
                .is_some_and(|r| r.ids().any(|id| id == *oid))
            || registry
                .unaccent
                .as_ref()
                .is_some_and(|r| r.ids().any(|id| id == *oid))
            || registry
                .vector
                .installation()
                .is_some_and(|r| r.ids().contains(oid)))
    }

    pub(super) fn validate_routines(&self) -> Result<()> {
        self.routines.validate(self)?;
        self.validate_partition_functions()?;
        self.validate_aggregates()?;
        for table in self.tables.values() {
            for index in &table.brin_indexes {
                if let Some(key) = &index.expression {
                    key.validate(&self.routines)?;
                }
            }
            for index in &table.ordered_indexes {
                if let Some(r) = &index.routine {
                    r.validate(&self.routines)?;
                }
            }
        }
        for oid in self.routines.operators.keys() {
            if !self.available_user_oid(oid)
                || self.routines.definitions.contains_key(oid)
                || self.routines.comparisons.contains_key(oid)
            {
                return Err(limit("invalid operator identity"));
            }
        }
        for (oid, definition) in &self.routines.definitions {
            if let Some(sig) = definition
                .sql
                .as_ref()
                .filter(|s| s.atomic_targets.is_some())
            {
                let (source, targets) =
                    self.atomic_inserts(&definition.name, sig, &definition.body)?;
                if source != definition.body || sig.atomic_targets.as_ref() != Some(&targets) {
                    return Err(SqlError::new("2BP01", "SQL procedure target changed"));
                }
            }
            if !self.available_user_oid(oid)
                || definition.schema == "pg_catalog"
                || definition.schema == "public" && conflicts_with_public_function(&definition.name)
                || self.routine_namespace(&definition.schema) != Some(definition.namespace)
            {
                return Err(limit("invalid stored function identity or namespace"));
            }
        }
        Ok(())
    }

    pub(super) fn create_function(
        &mut self,
        name: RelationName,
        mut body: super::super::routines::Body,
        replace: bool,
        context: EvaluationContext<'_>,
    ) -> Result<()> {
        let schema = self.function_schema(&name, context.search_path)?;
        if let Some(sig) = body.sql.as_mut().filter(|s| s.atomic_targets.is_some()) {
            let (source, targets) = self.atomic_inserts(&name.name, sig, &body.source)?;
            sig.atomic_targets = Some(targets);
            body.source = source;
        }
        // Keep public routines separate from builtin and extension signatures.
        if schema == "public" && conflicts_with_public_function(&name.name) {
            return Err(SqlError::new(
                "0A000",
                "function name conflicts with a built-in or extension signature",
            ));
        }
        if self
            .aggregate_oid(&schema, &name.name, &body.types())
            .is_some()
        {
            return Err(SqlError::new("42809", "cannot change routine kind"));
        }
        let old = self
            .routines
            .resolve_signature(&schema, &name.name, &body.types());
        let super::super::routines::Body {
            source: body,
            sql,
            event,
        } = body;
        if let Some(oid) = old {
            let previous = &self.routines.definitions[&oid];
            if replace
                && previous.sql.as_ref().is_some_and(|s| s.procedure)
                    != sql.as_ref().is_some_and(|s| s.procedure)
            {
                return Err(SqlError::new("42809", "cannot change routine kind"));
            }
            if replace
                && (previous.event != event
                    || previous.sql.as_ref().map(|s| s.result) != sql.as_ref().map(|s| s.result))
            {
                return Err(SqlError::new(
                    "42P13",
                    "cannot change return type of existing function",
                ));
            }
            if let (Some(a), Some(b)) = (&previous.sql, &sql) {
                if replace
                    && (a.setof != b.setof || (a.result == Type::Record && a.outputs != b.outputs))
                {
                    return Err(SqlError::new(
                        "42P13",
                        "cannot change return type of existing function",
                    ));
                }
                if replace
                    && a.args
                        .iter()
                        .zip(&b.args)
                        .any(|((n, _), (m, _))| n.is_some() && n != m)
                {
                    return Err(SqlError::new(
                        "42P13",
                        "cannot change name of input parameter",
                    ));
                }
            }
        }
        if old.is_some() && !replace {
            return Err(SqlError::new(
                "42723",
                format!(
                    "function \"{}\" already exists with same argument types",
                    name.name
                ),
            ));
        }
        if body.len() > super::super::plpgsql::MAX_BODY_BYTES || body.contains('\0') {
            return Err(limit("invalid or oversized function body"));
        }
        if event {
            crate::sql::parser::login::compile(&body)?;
        } else if sql.is_none() && context.check_function_bodies {
            super::super::plpgsql::Program::compile(&body)?;
        }
        let mut candidate = self.clone();
        let mut sql = sql;
        if let Some(signature) = sql.as_mut() {
            candidate.bind_row_types(signature)?;
        }
        let oid = match old {
            Some(oid) => oid,
            None => candidate.reserve_relation_oid()?,
        };
        candidate.routines.invalidate();
        candidate.routines.definitions.insert(
            oid,
            super::super::routines::Definition {
                namespace: self
                    .routine_namespace(&schema)
                    .expect("validated namespace"),
                schema,
                name: name.name,
                body,
                event,
                sql,
            },
        );
        if let Some(q) = candidate.routines.definitions[&oid].scalar_lookup()? {
            let plan = super::prepare_select_with_parameters_with_context(
                q,
                &candidate,
                &[Type::Text],
                context.into(),
            )?;
            if !matches!(plan.describe().as_slice(),[c] if c.ty==Type::Text) {
                return Err(SqlError::new(
                    "42P13",
                    "return type mismatch in SQL function",
                ));
            }
        }
        if let Some(actor) = context.role_oid.filter(|_| old.is_none()) {
            candidate.namespaces.acls.own(oid, actor);
        }
        candidate.routine_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(in super::super) fn remap_function(
        &mut self,
        schema: &str,
        name: &str,
        types: &[Type],
        oid: u32,
    ) -> Result<()> {
        let old = self
            .routines
            .resolve_signature(schema, name, types)
            .ok_or_else(|| limit("created function missing"))?;
        if old != oid {
            if self.routines.definitions.contains_key(&oid) {
                return Err(limit("function identity collision"));
            }
            let definition = self
                .routines
                .definitions
                .remove(&old)
                .expect("resolved function");
            self.routines.invalidate();
            self.routines.definitions.insert(oid, definition);
            self.namespaces.acls.move_owner(old, oid);
        }
        self.next_relation_oid = Some(self.next_relation_oid.unwrap_or(0).max(u64::from(oid) + 1));
        self.routine_catalog.take();
        self.validate_routines()
    }

    pub(super) fn alter_routine(
        &mut self,
        change: crate::sql::parser::function::Alter,
        path: crate::sql::SearchPath,
    ) -> Result<&'static str> {
        use crate::sql::parser::function::{Alter, AlterAction};
        let Alter {
            kind,
            name,
            args,
            action,
            position,
        } = change;
        let schema = self.function_schema(&name, path)?;
        let args = if let Some(args) = args {
            args
        } else {
            let mut candidates = self.routines.named(&schema, &name.name).filter(|(_, d)| {
                kind == RoutineKind::Routine
                    || d.sql.as_ref().is_some_and(|sig| sig.procedure)
                        == (kind == RoutineKind::Procedure)
            });
            let (_, def) = candidates.next().ok_or_else(|| {
                SqlError::new(
                    "42883",
                    format!("could not find a {} named \"{name}\"", kind.name()),
                )
            })?;
            if candidates.next().is_some() {
                return Err(SqlError::new(
                    "42725",
                    format!("{} name \"{name}\" is not unique", kind.name()),
                )
                .hint(format!(
                    "Specify the argument list to select the {} unambiguously.",
                    kind.name()
                )));
            }
            def.types()
        };
        let types = args
            .iter()
            .map(|t| t.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        let id = self
            .routines
            .resolve_signature(&schema, &name.name, &args)
            .ok_or_else(|| {
                SqlError::new(
                    "42883",
                    format!("{} {name}({types}) does not exist", kind.name()),
                )
            })?;
        let def = &self.routines.definitions[&id];
        let procedure = def.sql.as_ref().is_some_and(|s| s.procedure);
        if kind != RoutineKind::Routine && procedure != (kind == RoutineKind::Procedure) {
            return Err(SqlError::new(
                "42809",
                format!("{name}({types}) is not a {}", kind.name()),
            ));
        }
        match action {
            AlterAction::Rename(new_name) => {
                if schema == "public" && conflicts_with_public_function(&new_name) {
                    return Err(SqlError::new(
                        "0A000",
                        "function name conflicts with a built-in or extension signature",
                    ));
                }
                if self
                    .routines
                    .resolve_signature(&schema, &new_name, &args)
                    .is_some()
                    || self.aggregate_oid(&schema, &new_name, &args).is_some()
                {
                    return Err(SqlError::new(
                        "42723",
                        format!(
                            "function {new_name}({types}) already exists in schema \"{schema}\""
                        ),
                    ));
                }
                if def
                    .sql
                    .as_ref()
                    .is_some_and(|s| s.atomic_targets.as_ref().is_some_and(|ids| !ids.is_empty()))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "cannot rename a procedure with bound INSERT targets",
                    ));
                }
                self.routines.definitions.get_mut(&id).unwrap().name = new_name;
            }
            attribute => {
                if procedure {
                    return Err(SqlError::new(
                        "42P13",
                        "invalid attribute in procedure definition",
                    )
                    .at(position));
                }
                let signature = self
                    .routines
                    .definitions
                    .get_mut(&id)
                    .unwrap()
                    .sql
                    .as_mut()
                    .filter(|s| !s.internal && s.module.is_none() && !s.plpgsql)
                    .ok_or_else(|| SqlError::new("0A000", "unsupported function attributes"))?;
                match attribute {
                    AlterAction::Volatility(v) => signature.volatility = v,
                    AlterAction::Strict => signature.strict = true,
                    _ => unreachable!(),
                }
            }
        }
        self.routines.invalidate();
        self.routine_catalog.take();
        Ok(match kind {
            RoutineKind::Routine => "ALTER ROUTINE",
            RoutineKind::Function => "ALTER FUNCTION",
            RoutineKind::Procedure => "ALTER PROCEDURE",
        })
    }

    pub(super) fn drop_routine(
        &mut self,
        name: RelationName,
        types: Option<&[Type]>,
        path: super::super::SearchPath,
        target: RoutineKind,
    ) -> Result<()> {
        self.drop_routine_signature(name, types, path, target, false)
    }
    pub(super) fn drop_routine_signature(
        &mut self,
        name: RelationName,
        types: Option<&[Type]>,
        path: super::super::SearchPath,
        target: RoutineKind,
        include_outputs: bool,
    ) -> Result<()> {
        let kind = target.name();
        if name.schema.is_none() && path == super::super::SearchPath::Empty {
            return Err(SqlError::new(
                "42883",
                format!("{kind} {}() does not exist", name),
            ));
        }
        let schema = self.function_schema(&name, path)?;
        // With a signature, report a wrong object kind. Without one,
        // resolve ambiguity among objects eligible for the requested kind.
        let acceptable = |procedure| {
            target == RoutineKind::Routine || (target == RoutineKind::Procedure) == procedure
        };
        let (first, ambiguous) = {
            let functions = self
                .routines
                .named(&schema, &name.name)
                .filter_map(|(id, d)| {
                    let procedure = d.sql.as_ref().is_some_and(|s| s.procedure);
                    types
                        .map_or_else(
                            || acceptable(procedure),
                            |t| {
                                t == d.types()
                                    || include_outputs
                                        && d.sql.as_ref().is_some_and(|s| {
                                            s.procedure
                                                && s.declared_args()
                                                    .into_iter()
                                                    .map(|(_, ty, _)| ty)
                                                    .eq(t.iter().copied())
                                        })
                            },
                        )
                        .then_some(id)
                });
            let aggregates = self.routines.aggregates.iter().filter_map(|(&id, agg)| {
                (agg.schema == schema
                    && agg.name == name.name
                    && types.map_or_else(|| acceptable(false), |t| t == agg.args))
                .then_some(id)
            });
            let mut candidates = functions.chain(aggregates);
            (candidates.next(), candidates.next().is_some())
        };
        let signature = || {
            let args = types
                .unwrap_or_default()
                .iter()
                .map(|t| t.display_name())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{name}({args})")
        };
        let oid = first.ok_or_else(|| {
            if types.is_none() {
                SqlError::new("42883", format!("could not find a {kind} named \"{name}\""))
            } else {
                SqlError::new("42883", format!("{kind} {} does not exist", signature()))
            }
        })?;
        if ambiguous {
            let err = SqlError::new("42725", format!("{kind} name \"{name}\" is not unique"));
            return Err(if types.is_none() {
                err.hint(format!(
                    "Specify the argument list to select the {kind} unambiguously."
                ))
            } else {
                err
            });
        }
        let procedure = self
            .routines
            .definitions
            .get(&oid)
            .and_then(|d| d.sql.as_ref())
            .is_some_and(|s| s.procedure);
        if !acceptable(procedure) {
            return Err(SqlError::new(
                "42809",
                format!("{} is not a {kind}", signature()),
            ));
        }
        if let Some(table) = self.partition_function_user(oid) {
            let signature = format!("{name}(integer)");
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop function {signature} because other objects depend on it"),
            )
            .detail(format!("table {table} depends on function {signature}"))
            .hint("Use DROP ... CASCADE to drop the dependent objects too."));
        }
        if let Some(agg) = self.routines.aggregates.get(&oid) {
            if target == RoutineKind::Function {
                return Err(
                    SqlError::new("42809", format!("{name} is an aggregate function"))
                        .hint("Use DROP AGGREGATE to drop aggregate functions."),
                );
            }
            let drop = crate::sql::parser::aggregate::Ddl::Drop(name, agg.args.clone());
            return self.aggregate_ddl(drop, path).map(|_| ());
        }
        if self
            .routines
            .aggregates
            .values()
            .any(|a| a.functions.contains(&oid))
        {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop function {name} because other objects depend on it"),
            ));
        }
        for definition in self.materializations.values() {
            if view_query::StoredQuery::decode(definition.as_bytes())?.uses_function(oid) {
                return Err(SqlError::new(
                    "2BP01",
                    format!("cannot drop function {name} because other objects depend on it"),
                ));
            }
        }
        let base = &self.enum_types().base;
        if let Some((&id, _)) = base.types.iter().find(|(_, def)| {
            def.as_ref()
                .is_some_and(|d| d.codecs().any(|(id, _)| id == oid))
        }) {
            return Err(self.base_dependency(id, Some(oid)));
        }
        if base
            .casts
            .values()
            .any(|c| matches!(c.method,crate::sql::base::Method::Function(f,_) if f==oid))
            || self
                .tables
                .values()
                .any(|t| t.triggers.iter().any(|trigger| trigger.function == oid))
            || self.tables.values().any(|t| {
                t.brin_indexes
                    .iter()
                    .any(|i| i.expression.as_ref().is_some_and(|e| e.oid == oid))
                    || t.ordered_indexes
                        .iter()
                        .any(|i| i.routine.as_ref().is_some_and(|r| r.references(oid)))
            })
            || self.hash_function_dependency(oid)
            || self.events.references(oid)
        {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop function {name}() because other objects depend on it"),
            ));
        }
        let mut remaining = self.routines.clone();
        remaining.invalidate();
        remaining.definitions.remove(&oid);
        remaining.validate(self).map_err(|_| {
            SqlError::new(
                "2BP01",
                format!("cannot drop function {name} because other objects depend on it"),
            )
        })?;
        self.namespaces.acls.remove_rights(oid);
        self.remove_hash_support(oid);
        self.routines = remaining;
        self.routine_catalog.take();
        Ok(())
    }

    pub(super) fn routine_table(&self) -> Table {
        let fields = [
            ("oid", Type::Oid),
            ("proname", Type::Name),
            ("pronamespace", Type::Oid),
            ("prorettype", Type::Oid),
            ("pronargs", Type::Int2),
            ("prosrc", Type::Text),
            ("provolatile", Type::Char),
            ("proisstrict", Type::Bool),
            ("prosecdef", Type::Bool),
            ("proparallel", Type::Char),
            ("prokind", Type::Char),
            ("proretset", Type::Bool),
            ("proleakproof", Type::Bool),
            (
                "proargtypes",
                Type::Scalar(super::super::discovery::Kind::OidVector),
            ),
            ("prolang", Type::Oid),
            ("provariadic", Type::Oid),
            ("pronargdefaults", Type::Int2),
            ("proargdefaults", Type::PgNodeTree),
            ("probin", Type::Text),
            ("prosqlbody", Type::PgNodeTree),
            (
                "proallargtypes",
                Type::Array(crate::sql::array::Element::Oid),
            ),
            ("proargmodes", Type::Array(crate::sql::array::Element::Char)),
            ("proargnames", Type::Array(crate::sql::array::Element::Text)),
            ("proowner", Type::Oid),
            ("procost", Type::Float4),
            ("prorows", Type::Float4),
            ("prosupport", Type::Regproc),
            ("tableoid", Type::Oid),
            ("protrftypes", Type::Array(crate::sql::array::Element::Oid)),
        ];
        let mut observed = BTreeSet::new();
        let mut table = Table {
            tablespace: None,
            heap: None,
            unlogged: false,
            autovacuum_disabled: false,
            options: None,
            estimated_rows: None,
            null_counts: None,
            attribute_stats: Vec::new(),
            primary_key: None,
            parents: Vec::new(),
            inherited_slots: Vec::new(),
            dropped_slots: Vec::new(),
            declared_local: Vec::new(),
            foreign_keys: Vec::new(),
            triggers: Vec::new(),
            rules: Vec::new(),
            unique_indexes: Vec::new(),
            ordered_indexes: Vec::new(),
            gist_indexes: Vec::new(),
            brin_indexes: Vec::new(),
            gin_indexes: Vec::new(),
            columns: fields
                .iter()
                .map(|(name, ty)| Column {
                    qualifier: Some("pg_proc".into()),
                    name: (*name).into(),
                    ty: *ty,
                })
                .collect(),
            rows: self
                .routines
                .definitions
                .iter()
                .map(|(oid, d)| {
                    vec![
                        Value::Integer(i64::from(*oid)),
                        Value::Text(d.name.clone()),
                        Value::Integer(i64::from(d.namespace)),
                        Value::Integer(
                            d.sql
                                .as_ref()
                                .map_or(if d.event { 3838 } else { 2279 }, |s| {
                                    i64::from(s.result.oid())
                                }),
                        ),
                        Value::Integer(d.sql.as_ref().map_or(0, |s| s.args.len() as i64)),
                        Value::Text(
                            if d.sql
                                .as_ref()
                                .is_some_and(|s| s.return_body || s.atomic_targets.is_some())
                            {
                                String::new()
                            } else {
                                d.body.clone()
                            },
                        ),
                        Value::Byte(d.sql.as_ref().map_or(b'v', |s| s.volatility)),
                        Value::Bool(d.sql.as_ref().is_some_and(|s| s.strict)),
                        Value::Bool(false),
                        Value::Byte(d.sql.as_ref().map_or(b'u', |s| s.parallel)),
                        Value::Byte(if d.sql.as_ref().is_some_and(|s| s.procedure) {
                            b'p'
                        } else {
                            b'f'
                        }),
                        Value::Bool(d.sql.as_ref().is_some_and(|s| s.setof)),
                        Value::Bool(d.sql.as_ref().is_some_and(|s| s.leakproof)),
                        Value::Scalar(
                            super::super::discovery::Kind::OidVector,
                            d.types()
                                .iter()
                                .map(|t| t.oid().to_string())
                                .collect::<Vec<_>>()
                                .join(" "),
                        ),
                        Value::Integer(routine_language(d)),
                    ]
                })
                .chain(input_rows(self))
                .chain(builtin_rows())
                .chain(crate::sql::type_metadata::rows().map(|mut row| {
                    row.push(Value::Integer(INTERNAL_LANGUAGE));
                    row
                }))
                .map(|mut row| {
                    // User argument metadata is populated by procedure_fields::extend.
                    row.push(Value::Integer(0));
                    row
                })
                .chain(
                    self.routines
                        .aggregates
                        .iter()
                        .map(|(&oid, a)| a.procedure(oid)),
                )
                .chain(crate::sql::aggregate_catalog::procedures())
                .chain(crate::sql::conversion_catalog::procedures())
                .map(|mut row| {
                    procedure_fields::extend(self, &mut row);
                    let Value::Integer(id) = row[0] else {
                        unreachable!()
                    };
                    observed.insert(id);
                    row.push(Value::Integer(1255));
                    row.push(Value::Null);
                    row
                })
                .collect::<Vec<_>>()
                .into(),
            checks: Default::default(),
            not_null: Default::default(),
            constraint_oids: Default::default(),
            replica: None,
            not_null_format: Some(1),
            not_null_names: Some(Default::default()),
            defaults: Default::default(),
        };
        // Keep executable and extension definitions authoritative. Fill the
        // remaining references with the linked bootstrap signatures.
        table.rows.extend(
            catalog_links::bootstrap("pg_proc")
                .rows
                .iter()
                .filter(|r| matches!(r[0],Value::Integer(id) if !observed.contains(&id)))
                .map(|r| {
                    let mut row = r.clone();
                    row.push(Value::Integer(1255));
                    row.push(Value::Null); // no transform types on bootstrap support procedures
                    row
                })
                .collect(),
        );
        // The pinned pg_proc catalog index orders overloaded functions by
        // argument vector and then namespace after their name.
        let key = ordered_index::Build {
            dedup: None,
            name: "pg_proc_proname_args_nsp_index".into(),
            columns: vec![1, 13, 2],
            order: vec![Default::default(); 3],
            expressions: vec![],
            predicate: None,
            fillfactor: None,
        };
        if let Ok(index) =
            ordered_index::Definition::build(key, &table, EvaluationContext::default())
        {
            table.ordered_indexes.push(index);
        }
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Database, Session, run};
    use std::sync::Arc;
    use tokio::sync::Mutex;

    #[test]
    fn procedures_validate_empty_blocks_at_creation_and_recovery() {
        let mut catalog = Catalog::default();
        run(
            "CREATE PROCEDURE p(a int) LANGUAGE plpgsql AS $$begin end;$$",
            &mut catalog,
        )
        .unwrap();
        let oid = catalog.function_oid("public", "p", &[Type::Int4]).unwrap();
        for sql in [
            "CREATE OR REPLACE PROCEDURE p(a int) LANGUAGE plpgsql AS $$begin raise exception 'fail'; end;$$",
            "CREATE OR REPLACE PROCEDURE p(a int) LANGUAGE plpgsql AS $$begin end; begin end;$$",
            "CREATE PROCEDURE p(a int, a int) LANGUAGE plpgsql AS $$begin end;$$",
            "CREATE PROCEDURE p() LANGUAGE sql AS 'create table bad(i int)'",
            "CREATE PROCEDURE p() LANGUAGE plpgsql AS $$begin$$",
            "SELECT p(1)",
        ] {
            assert!(run(sql, &mut catalog).is_err(), "{sql}");
        }
        run("CALL p(1)", &mut catalog).unwrap();
        catalog.routines.definitions.get_mut(&oid).unwrap().body = "begin commit; end".into();
        assert!(catalog.validate().is_err());
    }

    #[test]
    fn count_limits_and_failed_replacement_leave_catalog_intact() {
        let mut catalog = Catalog::default();
        run(
            "CREATE AGGREGATE sum_custom(int) (stype=int, sfunc=int4pl)",
            &mut catalog,
        )
        .unwrap();
        for n in 0..super::super::super::routines::MAX_ROUTINES - 1 {
            run(&format!("CREATE FUNCTION f{n}() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$"), &mut catalog).unwrap();
        }
        let before = serde_json::to_vec(&catalog).unwrap();
        assert_eq!(run("CREATE FUNCTION overflow() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$", &mut catalog).err().unwrap().code, "54000");
        assert_eq!(
            run(
                "CREATE AGGREGATE overflow_agg(int) (stype=int,sfunc=int4pl)",
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
        assert_eq!(run("CREATE OR REPLACE FUNCTION f0() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW;$$", &mut catalog).err().unwrap().code, "42601");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
        let oid = catalog.function_oid("public", "f0", &[]);
        run("CREATE OR REPLACE FUNCTION f0() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NULL; END$$", &mut catalog).unwrap();
        assert_eq!(catalog.function_oid("public", "f0", &[]), oid);
        catalog.validate().unwrap();
    }

    #[test]
    fn stored_bodies_execute_replace_and_roundtrip() {
        let mut catalog = Catalog::default();
        run("CREATE SCHEMA routines", &mut catalog).unwrap();
        run("CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$", &mut catalog).unwrap();
        let oid = catalog.function_oid("routines", "guard", &[]).unwrap();
        let invoke = |c: &Catalog| {
            c.routines.invoke(
                oid,
                &[],
                &mut [],
                EvaluationContext::default(),
                "INSERT",
                false,
            )
        };
        assert_eq!(
            invoke(&catalog).unwrap(),
            super::super::super::plpgsql::Action::Keep
        );
        run("CREATE OR REPLACE FUNCTION routines.guard() RETURNS trigger AS $$BEGIN RAISE EXCEPTION 'blocked'; END$$ LANGUAGE plpgsql", &mut catalog).unwrap();
        assert_eq!(catalog.function_oid("routines", "guard", &[]), Some(oid));
        let recovered: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        recovered.validate().unwrap();
        assert_eq!(invoke(&recovered).unwrap_err().message, "blocked");
        run("DROP FUNCTION routines.guard()", &mut catalog).unwrap();
        assert_eq!(invoke(&catalog).unwrap_err().code, "42704");
    }

    #[test]
    fn deferred_validation_survives_recovery_without_becoming_noop() {
        let mut catalog = Catalog::default();
        let sql =
            "CREATE FUNCTION invalid() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW;$$";
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42601");
        assert!(catalog.routines.definitions.is_empty());
        let statement = super::super::super::parser::parse(sql).unwrap();
        execute_with_context(
            statement,
            &mut catalog,
            EvaluationContext {
                check_function_bodies: false,
                ..Default::default()
            },
        )
        .unwrap();
        let restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
        let oid = restored.function_oid("public", "invalid", &[]).unwrap();
        assert_eq!(
            restored
                .routines
                .invoke(
                    oid,
                    &[],
                    &mut [],
                    EvaluationContext::default(),
                    "INSERT",
                    false
                )
                .unwrap_err()
                .code,
            "42601"
        );
    }

    #[test]
    fn registry_bounds_corruption_and_legacy_catalogs() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE identity_collision (n int)", &mut catalog).unwrap();
        run(
            "CREATE FUNCTION guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$",
            &mut catalog,
        )
        .unwrap();
        let oid = catalog.function_oid("public", "guard", &[]).unwrap();
        let base = serde_json::to_value(&catalog).unwrap();
        for field in ["schema", "namespace", "body", "name"] {
            let mut bad = base.clone();
            bad["routines"]["definitions"][oid.to_string()][field] = match field {
                "namespace" => serde_json::json!(999),
                "body" => serde_json::json!("bad\0body"),
                "name" => serde_json::json!("now"),
                _ => serde_json::json!("missing"),
            };
            let bad: Catalog = serde_json::from_value(bad).unwrap();
            assert!(bad.validate().is_err());
        }
        let mut bad = catalog.clone();
        let definition = bad.routines.definitions.remove(&oid).unwrap();
        bad.routines
            .definitions
            .insert(bad.relation_oids["identity_collision"], definition);
        assert!(bad.validate().is_err());
        let mut legacy = serde_json::to_value(Catalog::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("routines");
        let legacy: Catalog = serde_json::from_value(legacy).unwrap();
        legacy.validate().unwrap();
        assert!(legacy.routines.definitions.is_empty());
        let table = catalog.routine_table();
        let builtin = Catalog::default().routine_table();
        assert!(
            catalog.routines.bytes() + builtin.metadata_bytes() + builtin.rows.bytes()
                >= table.metadata_bytes() + table.rows.bytes()
        );
    }

    #[tokio::test]
    async fn rollback_reserves_identity_and_replacement_is_atomic() {
        let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
        let create =
            "CREATE FUNCTION guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$";
        session.query("BEGIN").await.unwrap();
        session.query(create).await.unwrap();
        let first = session
            .query("SELECT oid FROM pg_proc WHERE proname='guard'")
            .await
            .unwrap()
            .0
            .rows;
        session.query("ROLLBACK").await.unwrap();
        session.query(create).await.unwrap();
        let second = session
            .query("SELECT oid FROM pg_proc WHERE proname='guard'")
            .await
            .unwrap()
            .0
            .rows;
        assert_ne!(first, second);
        session.query("BEGIN").await.unwrap();
        session.query("CREATE OR REPLACE FUNCTION guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NULL; END$$").await.unwrap();
        assert_eq!(
            second,
            session
                .query("SELECT oid FROM pg_proc WHERE proname='guard'")
                .await
                .unwrap()
                .0
                .rows
        );
        session.query("ROLLBACK").await.unwrap();
        assert_eq!(
            session
                .query("SELECT prosrc FROM pg_proc WHERE proname='guard'")
                .await
                .unwrap()
                .0
                .rows,
            vec![vec![Value::Text("BEGIN RETURN NEW; END".into())]]
        );
        assert_eq!(
            session.query("SELECT guard()").await.err().unwrap().code,
            "0A000"
        );
        assert_eq!(
            session
                .query("SELECT 'guard'::regproc::text")
                .await
                .unwrap()
                .0
                .rows,
            vec![vec![Value::Text("guard".into())]]
        );
    }
}
