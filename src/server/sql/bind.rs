pub(super) mod column_hint;
mod temporal;
use super::parser::{Expr, ExprKind};
use super::types::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub qualifier: Option<String>,
    pub name: String,
    pub ty: Type,
}
#[derive(Clone, Debug)]
pub struct Bound {
    pub kind: Kind,
    pub ty: Type,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum LengthUnit {
    Characters,
    Bytes,
    Bits,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    BackendPid,
    TempNamespace,
    RowNumber,
    Lag(Box<Bound>),
    TransactionTimestamp(Option<u8>),
    RandomUuid(super::functions::Function),
    UuidFunction(super::functions::Function, Vec<Bound>),
    Random,
    ClockTimestamp,
    Nextval(u64),
    InferredParameter(super::inference::Parameter),
    Parameter(usize),
    Literal(Value),
    Column(usize),
    Registered(Box<Bound>, bool, usize),
    LargeObject(super::large_object::Operation, Vec<Bound>),
    Txid(super::txid::Function, Vec<Bound>),
    Perform(Box<Bound>, Box<(String, String, String)>),
    Cast(Box<Bound>, bool),
    Floor(Box<Bound>),
    IsFinite(Box<Bound>),
    Justify(super::clock_types::Justify, Box<Bound>),
    Abs(Box<Bound>),
    Size(super::functions::Function, Vec<Bound>),
    UnaryPlus(Box<Bound>),
    UnaryMinus(Box<Bound>),
    IntegerNot(Box<Bound>),
    Not(Box<Bound>),
    Binary(String, Box<Bound>, Box<Bound>),
    Is(Box<Bound>, Option<bool>, bool),
    Valid(Box<Bound>, Box<Bound>),
    ExtractEpoch(Box<Bound>),
    TimestampAge(Box<Bound>, Box<Bound>),
    CharLength(Box<Bound>, LengthUnit),
    PathFunction(super::functions::Function, Box<Bound>),
    GeometryProperty(super::geometry::Property, Box<Bound>),
    ScalarOutput(super::functions::Function, Box<Bound>),
    MacFunction(super::functions::Function, Box<Bound>),
    Masklen(Box<Bound>),
    CaseMap(super::collation::Transform, Box<Bound>),
    Md5(Box<Bound>),
    TableIsVisible(Box<Bound>),
    TypeIsVisible(Box<Bound>),
    PartitionRoot(Box<Bound>),
    PartitionKeyDef(Box<Bound>),
    PartitionConstraintDef(Box<Bound>),
    Publishable(Box<Bound>),
    CurrentSchemas(Box<Bound>),
    Geometry(super::functions::Function, Box<Bound>, Box<Bound>),
    TextSearch(super::functions::Function, Box<Bound>, Box<Bound>),
    Encoding(super::functions::Function, Box<Bound>, Box<Bound>),
    ColumnFunction(super::functions::Function, Vec<Bound>),
    ArrayPosition(Box<Bound>, Box<Bound>),
    TextLeft(Box<Bound>, Box<Bound>),
    Input(Type, Box<Bound>),
    IndexDefinition(Vec<Bound>),
    Subscripts(Box<Bound>, Box<Bound>, bool),
    HashPartition(Vec<Bound>, bool),
    Identifier(super::functions::Function, Vec<Bound>, bool),
    BitString(super::bits::Op, Vec<Bound>),
    BinaryString(super::functions::Function, Vec<Bound>),
    Zone(super::zone_call::Operation, Vec<Bound>),
    Network(String, Vec<Bound>),
    XmlMapping(super::xml_mapping::Operation, Vec<Bound>),
    HashValue(bool, Vec<Bound>),
    AclCall(bool, Vec<Bound>),
    FloatMath(super::float_math::Op, Vec<Bound>),
    WidthBucket(Vec<Bound>),
    TimePart(Vec<Bound>, bool),
    Search(super::tsvector::edit::Function, Vec<Bound>),
    Unicode(super::functions::Function, Vec<Bound>),
    SchemaPrivilege(Vec<Bound>),
    Similar(Vec<Bound>),
    Replace(Vec<Bound>),
    StringInput(Vec<Bound>),
    TimestampInput(Vec<Bound>),
    Cash(super::functions::Function, Vec<Bound>),
    NumericInput(Vec<Bound>),
    VectorInput(super::vector_catalog::Kind, u32, u32, Vec<Bound>),
    ArraySlice(Vec<Bound>),
    ArrayInput(Vec<Bound>),
    ArrayRows(super::array::Element, Vec<Bound>),
    ArrayConstructor(super::array::Element, Vec<Bound>, bool),
    MultiRange(super::int4range::multirange::Op, Vec<Bound>),
    NumericCall(super::numeric::rounding::Op, Vec<Bound>),
    RangeCall(super::ranges::calls::Op, Vec<Bound>),
    RangeInput(Vec<Bound>, bool),
    EnumInput(Vec<Bound>),
    EnumFunction(super::functions::Function, Vec<Bound>),
    HstoreCall(super::hstore_functions::Operation, u32, u32, Vec<Bound>),
    TrigramCall(super::trigram_functions::Operation, u32, u32, Vec<Bound>),
    UnaccentCall(u32, u32, Vec<Bound>),
    SqlCall(Box<super::routines::Call>, Vec<Bound>),
    Coalesce(Vec<Bound>),
    NullIf(Box<Bound>, Box<Bound>),
    MinMax(bool, Vec<Bound>),
    Case(Vec<(Bound, Bound)>, Box<Bound>, Option<Box<Bound>>),
    In(Box<super::in_list::Plan>),
    Row(Vec<Bound>),
    RowCompare(String, Vec<Bound>),
    Field(Box<Bound>, usize),
    JsonBuildObject(Vec<Bound>),
    GroupedSelect(Box<Bound>, usize),
    ArrayProbe(Box<Bound>, usize, super::array::Element),
    ArraySelect(Box<Bound>, usize, super::array::Element),
    Exists(usize, Vec<Bound>),
    ScalarSelect(usize),
    CorrelatedScalar(usize, Vec<Bound>, Box<Bound>),
    InSelect(Box<Bound>, usize, bool),
    ScalarArray(Box<super::scalar_array::Plan>),
}

impl PartialEq for Bound {
    fn eq(&self, other: &Self) -> bool {
        // Output labels do not change expression identity during ORDER BY binding.
        self.ty == other.ty && self.kind == other.kind
    }
}

pub(super) fn validate_enum_references(
    expr: &Bound,
    registry: &super::enums::Registry,
) -> Result<()> {
    if matches!(expr.ty, Type::Vector(identity) if !identity.registered(registry)) {
        return Err(SqlError::new(
            "42704",
            "vector type identity no longer exists",
        ));
    }
    if matches!(expr.ty, Type::Halfvec(identity) if !identity.registered(registry)) {
        return Err(SqlError::new(
            "42704",
            "halfvec type identity no longer exists",
        ));
    }
    if let Kind::VectorInput(kind, ty, function, _) = &expr.kind {
        if !super::vector_functions::identity_valid(*kind, *ty, *function, registry) {
            return Err(SqlError::new(
                "42704",
                "vector input function identity no longer exists",
            ));
        }
    }
    if let Kind::UnaccentCall(extension, function, _) = &expr.kind {
        if !super::unaccent_functions::identity_valid(*extension, *function, registry) {
            return Err(SqlError::new(
                "42704",
                "unaccent function identity no longer exists",
            ));
        }
    }
    if let Kind::TrigramCall(op, extension, function, _) = &expr.kind {
        if !super::trigram_functions::identity_valid(*op, *extension, *function, registry) {
            return Err(SqlError::new(
                "42704",
                "pg_trgm function identity no longer exists",
            ));
        }
    }
    if !registry.valid_domain(expr.ty)
        || matches!(expr.ty,Type::Hstore(oid) if registry.hstore_oid()!=Some(oid))
        || matches!(&expr.kind, Kind::Literal(Value::Hstore(oid,_)) if registry.hstore_oid()!=Some(*oid))
        || matches!(expr.ty,Type::Range(k) if !k.registered(registry))
        || matches!(expr.ty,Type::MultiRange(k) if !k.registered(registry))
        || matches!(expr.ty,Type::Enum(oid) if registry.definition(oid).is_none())
        || matches!(expr.ty,Type::Array(element @ super::array::Element::Enum(oid,_)) if registry.array_element(oid)!=Some(element))
        || matches!(&expr.kind,Kind::Literal(value) if !super::enums::valid_members(value,registry))
    {
        return Err(SqlError::new(
            "42704",
            "prepared enum type or value no longer exists",
        ));
    }
    let child = |expr: &Bound| validate_enum_references(expr, registry);
    match &expr.kind {
        Kind::CorrelatedScalar(_, probes, filter) => {
            child(filter)?;
            for probe in probes {
                child(probe)?;
            }
        }
        Kind::GroupedSelect(e, ..)
        | Kind::ArrayProbe(e, ..)
        | Kind::ArraySelect(e, ..)
        | Kind::InSelect(e, ..)
        | Kind::Registered(e, ..)
        | Kind::Perform(e, ..)
        | Kind::Cast(e, _)
        | Kind::PartitionRoot(e)
        | Kind::PartitionKeyDef(e)
        | Kind::PartitionConstraintDef(e)
        | Kind::Publishable(e)
        | Kind::TableIsVisible(e)
        | Kind::TypeIsVisible(e)
        | Kind::CurrentSchemas(e)
        | Kind::ExtractEpoch(e)
        | Kind::CharLength(e, _)
        | Kind::Field(e, _)
        | Kind::ScalarOutput(_, e)
        | Kind::IntegerNot(e)
        | Kind::MacFunction(_, e)
        | Kind::GeometryProperty(_, e)
        | Kind::PathFunction(_, e)
        | Kind::Masklen(e)
        | Kind::Md5(e)
        | Kind::CaseMap(_, e)
        | Kind::Input(_, e)
        | Kind::Lag(e)
        | Kind::Justify(_, e)
        | Kind::IsFinite(e)
        | Kind::Floor(e)
        | Kind::Abs(e)
        | Kind::UnaryPlus(e)
        | Kind::UnaryMinus(e)
        | Kind::Not(e)
        | Kind::Is(e, ..) => child(e)?,
        Kind::Binary(_, a, b)
        | Kind::Valid(a, b)
        | Kind::Subscripts(a, b, _)
        | Kind::Geometry(_, a, b)
        | Kind::Encoding(_, a, b)
        | Kind::TextSearch(_, a, b)
        | Kind::ArrayPosition(a, b)
        | Kind::TextLeft(a, b)
        | Kind::TimestampAge(a, b)
        | Kind::NullIf(a, b) => {
            child(a)?;
            child(b)?;
        }
        Kind::Size(_, args)
        | Kind::LargeObject(_, args)
        | Kind::Txid(_, args)
        | Kind::ArrayRows(_, args)
        | Kind::ArrayConstructor(_, args, _)
        | Kind::Exists(_, args)
        | Kind::RowCompare(_, args)
        | Kind::Row(args)
        | Kind::JsonBuildObject(args)
        | Kind::Coalesce(args)
        | Kind::MinMax(_, args)
        | Kind::ColumnFunction(_, args)
        | Kind::IndexDefinition(args)
        | Kind::BitString(_, args)
        | Kind::BinaryString(_, args)
        | Kind::HashPartition(args, _)
        | Kind::Identifier(_, args, _)
        | Kind::FloatMath(_, args)
        | Kind::WidthBucket(args)
        | Kind::AclCall(_, args)
        | Kind::HashValue(_, args)
        | Kind::XmlMapping(_, args)
        | Kind::Network(_, args)
        | Kind::Zone(_, args)
        | Kind::UuidFunction(_, args)
        | Kind::TimePart(args, _)
        | Kind::Search(_, args)
        | Kind::Unicode(_, args)
        | Kind::SchemaPrivilege(args)
        | Kind::Similar(args)
        | Kind::Replace(args)
        | Kind::StringInput(args)
        | Kind::VectorInput(_, _, _, args)
        | Kind::Cash(_, args)
        | Kind::NumericInput(args)
        | Kind::TimestampInput(args)
        | Kind::ArraySlice(args)
        | Kind::ArrayInput(args)
        | Kind::MultiRange(_, args)
        | Kind::NumericCall(_, args)
        | Kind::RangeCall(_, args)
        | Kind::RangeInput(args, _)
        | Kind::EnumFunction(_, args)
        | Kind::EnumInput(args)
        | Kind::HstoreCall(_, _, _, args)
        | Kind::SqlCall(_, args)
        | Kind::UnaccentCall(_, _, args)
        | Kind::TrigramCall(_, _, _, args) => {
            for arg in args {
                child(arg)?;
            }
        }
        Kind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                child(test)?;
            }
            for (a, b) in branches {
                child(a)?;
                child(b)?;
            }
            child(fallback)?;
        }
        Kind::ScalarArray(plan) => {
            child(&plan.left)?;
            child(&plan.array)?;
            child(&plan.comparison)?;
        }
        Kind::In(plan) => {
            child(&plan.left)?;
            for group in &plan.groups {
                if let Some(cmp) = &group.comparison {
                    child(cmp)?;
                }
                for arg in &group.values {
                    child(arg)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

// Volatile outputs can run after sorting unless sort keys or DISTINCT need
// them first. OFFSET still consumes evaluated rows.
pub(super) fn volatile(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Random
        | Kind::Identifier(
            super::functions::Function::Random
            | super::functions::Function::RandomNormal
            | super::functions::Function::SetSeed,
            _,
            _,
        )
        | Kind::ClockTimestamp
        | Kind::RandomUuid(_)
        | Kind::ColumnFunction(super::functions::Function::CurrTid, _)
        | Kind::UuidFunction(super::functions::Function::UuidV7, _)
        | Kind::LargeObject(..)
        | Kind::CorrelatedScalar(..) => true,
        Kind::SqlCall(call, args) => call.volatile || args.iter().any(volatile),
        Kind::GroupedSelect(e, ..)
        | Kind::ArrayProbe(e, ..)
        | Kind::ArraySelect(e, ..)
        | Kind::InSelect(e, ..)
        | Kind::Registered(e, ..)
        | Kind::Perform(e, ..)
        | Kind::Cast(e, _)
        | Kind::PartitionRoot(e)
        | Kind::PartitionKeyDef(e)
        | Kind::PartitionConstraintDef(e)
        | Kind::Publishable(e)
        | Kind::TableIsVisible(e)
        | Kind::TypeIsVisible(e)
        | Kind::CurrentSchemas(e)
        | Kind::ExtractEpoch(e)
        | Kind::CharLength(e, _)
        | Kind::Field(e, _)
        | Kind::ScalarOutput(_, e)
        | Kind::IntegerNot(e)
        | Kind::MacFunction(_, e)
        | Kind::GeometryProperty(_, e)
        | Kind::PathFunction(_, e)
        | Kind::Masklen(e)
        | Kind::Md5(e)
        | Kind::CaseMap(_, e)
        | Kind::Input(_, e)
        | Kind::Lag(e)
        | Kind::Justify(_, e)
        | Kind::IsFinite(e)
        | Kind::Floor(e)
        | Kind::Abs(e)
        | Kind::UnaryPlus(e)
        | Kind::UnaryMinus(e)
        | Kind::Not(e)
        | Kind::Is(e, ..) => volatile(e),
        Kind::Binary(_, a, b)
        | Kind::Valid(a, b)
        | Kind::Subscripts(a, b, _)
        | Kind::Geometry(_, a, b)
        | Kind::Encoding(_, a, b)
        | Kind::TextSearch(_, a, b)
        | Kind::ArrayPosition(a, b)
        | Kind::TextLeft(a, b)
        | Kind::TimestampAge(a, b)
        | Kind::NullIf(a, b) => volatile(a) || volatile(b),
        Kind::Size(_, args)
        | Kind::Txid(_, args)
        | Kind::ArrayRows(_, args)
        | Kind::ArrayConstructor(_, args, _)
        | Kind::Exists(_, args)
        | Kind::RowCompare(_, args)
        | Kind::Row(args)
        | Kind::JsonBuildObject(args)
        | Kind::Coalesce(args)
        | Kind::MinMax(_, args)
        | Kind::ColumnFunction(_, args)
        | Kind::IndexDefinition(args)
        | Kind::BitString(_, args)
        | Kind::BinaryString(_, args)
        | Kind::HashPartition(args, _)
        | Kind::Identifier(_, args, _)
        | Kind::FloatMath(_, args)
        | Kind::WidthBucket(args)
        | Kind::AclCall(_, args)
        | Kind::HashValue(_, args)
        | Kind::XmlMapping(_, args)
        | Kind::Network(_, args)
        | Kind::Zone(_, args)
        | Kind::UuidFunction(_, args)
        | Kind::TimePart(args, _)
        | Kind::Search(_, args)
        | Kind::Unicode(_, args)
        | Kind::SchemaPrivilege(args)
        | Kind::Similar(args)
        | Kind::Replace(args)
        | Kind::StringInput(args)
        | Kind::VectorInput(_, _, _, args)
        | Kind::Cash(_, args)
        | Kind::NumericInput(args)
        | Kind::TimestampInput(args)
        | Kind::ArraySlice(args)
        | Kind::ArrayInput(args)
        | Kind::MultiRange(_, args)
        | Kind::NumericCall(_, args)
        | Kind::RangeCall(_, args)
        | Kind::RangeInput(args, _)
        | Kind::EnumFunction(_, args)
        | Kind::EnumInput(args)
        | Kind::HstoreCall(_, _, _, args)
        | Kind::UnaccentCall(_, _, args)
        | Kind::TrigramCall(_, _, _, args) => args.iter().any(volatile),
        Kind::Case(branches, fallback, test) => {
            test.as_deref().is_some_and(volatile)
                || branches.iter().any(|(a, b)| volatile(a) || volatile(b))
                || volatile(fallback)
        }
        Kind::ScalarArray(plan) => volatile(&plan.left) || volatile(&plan.array),
        Kind::In(plan) => {
            volatile(&plan.left)
                || plan.groups.iter().any(|group| {
                    group.comparison.as_ref().is_some_and(volatile)
                        || group.values.iter().any(volatile)
                })
        }
        Kind::Nextval(_)
        | Kind::TransactionTimestamp(_)
        | Kind::InferredParameter(_)
        | Kind::Parameter(_)
        | Kind::BackendPid
        | Kind::TempNamespace
        | Kind::RowNumber
        | Kind::ScalarSelect(_)
        | Kind::Literal(_)
        | Kind::Column(_) => false,
    }
}

pub(super) fn text_concat_types(a: Type, b: Type) -> bool {
    let text = |ty| {
        matches!(
            ty,
            Type::Unknown
                | Type::Text
                | Type::Name
                | Type::Varchar(_)
                | Type::Character(_)
                | Type::Scalar(super::discovery::Kind::Bpchar)
        )
    };
    let printable = |ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Regclass);
    (text(a) && (text(b) || printable(b))) || (printable(a) && text(b))
}

pub(super) fn text_concat(a: Bound, b: Bound) -> Result<Bound> {
    Ok(Bound {
        kind: Kind::Binary(
            "||".into(),
            Box::new(coerce(a, Type::Text)?),
            Box::new(coerce(b, Type::Text)?),
        ),
        ty: Type::Text,
        label: "?column?".into(),
    })
}

pub fn coerce(expr: Bound, target: Type) -> Result<Bound> {
    coerce_mode(expr, target, false)
}

pub fn coerce_mode(expr: Bound, target: Type, explicit: bool) -> Result<Bound> {
    coerce_mode_with_context(expr, target, explicit, BindingContext::default())
}

pub fn coerce_with_context(expr: Bound, target: Type, context: BindingContext) -> Result<Bound> {
    coerce_mode_with_context(expr, target, false, context)
}

pub fn coerce_mode_with_context(
    expr: Bound,
    target: Type,
    explicit: bool,
    context: BindingContext,
) -> Result<Bound> {
    if super::network::accepts(expr.ty) && super::network::accepts(target) && expr.ty != target {
        let function = if target == Type::Inet { "inet" } else { "cidr" };
        return Ok(Bound {
            label: expr.label.clone(),
            ty: target,
            kind: Kind::Network(function.into(), vec![expr]),
        });
    }
    if expr.ty == Type::Unknown && target != Type::Unknown && matches!(expr.kind, Kind::Field(..)) {
        return Err(SqlError::new(
            "XX000",
            format!(
                "failed to find conversion function from unknown to {}",
                target.display_name()
            ),
        ));
    }
    if let (Type::Composite(id), Kind::Row(fields)) = (&target, &expr.kind) {
        let desc = context
            .enums
            .and_then(|r| r.base.composites.get(id))
            .ok_or_else(|| SqlError::new("42704", "unknown composite type"))?;
        if fields.len() != desc.len() {
            return Err(SqlError::new("42846", "composite field count mismatch"));
        }
        let fields = fields
            .iter()
            .zip(desc)
            .map(|(f, (label, ty))| {
                let mut value = coerce_mode_with_context(f.clone(), *ty, explicit, context)?;
                value.label = label.clone();
                Ok(value)
            })
            .collect::<Result<_>>()?;
        return Ok(Bound {
            ty: target,
            label: expr.label,
            kind: Kind::Row(fields),
        });
    }
    if (matches!(expr.ty, Type::Base(_)) || matches!(target, Type::Base(_)))
        && !matches!(expr.ty, Type::Domain(super::domains::Domain::UserBase(..)))
        && !matches!(target, Type::Domain(super::domains::Domain::UserBase(..)))
    {
        return super::base::coerce(expr, target, explicit, context);
    }
    if explicit
        && expr.ty == super::geometry::segment::LSEG
        && target == super::geometry::spatial::POINT
    {
        return Ok(Bound {
            ty: target,
            label: expr.label.clone(),
            kind: Kind::GeometryProperty(super::geometry::Property::Center, Box::new(expr)),
        });
    }
    if explicit
        && expr.ty == super::geometry::spatial::POINT
        && target == super::geometry::segment::BOX
    {
        return super::geometry::polygon::constructor("box", vec![expr], 0);
    }
    if explicit
        && (super::geometry::circle::conversion(expr.ty, target)
            || super::geometry::path::conversion(expr.ty, target))
    {
        return super::geometry::polygon::constructor(target.name(), vec![expr], 0);
    }
    // An oidvector is an oid array with a zero lower bound. Convert its
    // elements through the same cast as an explicit oid[]::regtype[].
    if expr.ty == Type::Scalar(super::discovery::Kind::OidVector)
        && target == Type::Array(super::array::Element::Regtype)
    {
        let array = coerce_mode_with_context(
            expr,
            Type::Array(super::array::Element::Oid),
            explicit,
            context,
        )?;
        return coerce_mode_with_context(array, target, explicit, context);
    }
    super::column_functions::validate_cast(expr.ty, target)?;
    super::regtype::validate_cast(expr.ty, target)?;
    // Qualified user type names need the executing role's schema grants.
    let schema_lookup = target == Type::Regtype
        && matches!(&expr.kind, Kind::Literal(Value::Text(name)) if name.contains('.'))
        && context.enums.is_some_and(|registry| {
            registry
                .definitions
                .values()
                .any(|def| def.array_schema().is_some())
        });
    if (schema_lookup
        || matches!(
            target,
            Type::AclItem | Type::Regnamespace | Type::Registered(_)
        ))
        && expr.ty == Type::Unknown
        && matches!(expr.kind, Kind::Literal(Value::Text(_)))
    {
        return Ok(Bound {
            ty: target,
            label: expr.label.clone(),
            kind: Kind::Cast(Box::new(expr), explicit),
        });
    }
    super::timetz::validate_cast(expr.ty, target)?;
    if expr.ty != target
        && (matches!(expr.ty, Type::Domain(_)) || matches!(target, Type::Domain(_)))
    {
        if matches!(
            expr.ty,
            Type::Domain(super::domains::Domain::UserVarchar(_))
        ) && target == Type::Text
        {
            return Ok(Bound {
                ty: target,
                label: expr.label.clone(),
                kind: Kind::Cast(Box::new(expr), explicit),
            });
        }
        let base = expr.ty.domain_base();
        let source = if base != expr.ty {
            Bound {
                ty: base,
                label: expr.label.clone(),
                kind: Kind::Cast(Box::new(expr), false),
            }
        } else {
            expr
        };
        let inner = coerce_mode_with_context(source, target.domain_base(), explicit, context)?;
        if matches!(target, Type::Domain(_)) {
            return Ok(Bound {
                label: inner.label.clone(),
                ty: target,
                kind: Kind::Cast(Box::new(inner), explicit),
            });
        }
        return Ok(inner);
    }
    if matches!(expr.ty, Type::Timestamptz(_)) || matches!(target, Type::Timestamptz(_)) {
        validate_timestamp_cast(expr.ty, target)?;
        if expr.ty == target {
            return Ok(expr);
        }
        if expr.ty == Type::Unknown {
            if let Kind::InferredParameter(parameter) = &expr.kind {
                parameter.coerce(target.base_type())?;
                return coerce_mode_with_context(
                    Bound {
                        ty: target.base_type(),
                        ..expr
                    },
                    target,
                    explicit,
                    context,
                );
            }
            if let Kind::Literal(value) = &expr.kind {
                return Ok(Bound {
                    kind: Kind::Literal(cast_context(
                        value.clone(),
                        expr.ty,
                        target,
                        explicit,
                        context.evaluation(),
                    )?),
                    ty: target,
                    label: expr.label,
                });
            }
        }
        return Ok(Bound {
            label: expr.label.clone(),
            ty: target,
            kind: Kind::Cast(Box::new(expr), explicit),
        });
    }
    if expr.ty == Type::Regclass || target == Type::Regclass {
        super::regclass::validate_cast(expr.ty.string_cast_type(), target.string_cast_type())?;
        if expr.ty == target {
            return Ok(expr);
        }
        if expr.ty == Type::Unknown {
            if !explicit
                && target == Type::Regclass
                && matches!(&expr.kind, Kind::Literal(Value::Text(_)))
            {
                return Err(SqlError::new(
                    "0A000",
                    "regclass literals require an explicit cast",
                ));
            }
            if let Kind::InferredParameter(parameter) = &expr.kind {
                parameter.coerce(target)?;
                return Ok(Bound { ty: target, ..expr });
            }
            if let Kind::Literal(value) = &expr.kind {
                return Ok(Bound {
                    kind: Kind::Literal(cast_context(
                        value.clone(),
                        expr.ty,
                        target,
                        explicit,
                        context.evaluation(),
                    )?),
                    ty: target,
                    label: expr.label,
                });
            }
        }
        return Ok(Bound {
            label: expr.label.clone(),
            ty: target,
            kind: Kind::Cast(Box::new(expr), explicit),
        });
    }
    if expr.ty.is_numeric() || target.is_numeric() {
        super::numeric::validate_cast(expr.ty, target)?;
    }
    super::discovery::validate_cast(expr.ty, target)?;
    super::bits::validate_cast(expr.ty, target)?;
    super::lsn::validate_cast(expr.ty, target)?;
    super::uuid::validate_cast(expr.ty, target)?;
    super::halfvec_cast::validate_cast(expr.ty, target)?;
    super::vector_cast::validate_cast(expr.ty, target)?;
    super::hstore_cast::validate_cast(expr.ty, target)?;
    super::enums::validate_cast(expr.ty, target)?;
    super::int4range::validate_cast(expr.ty, target)?;
    super::tsvector::validate_cast(expr.ty, target)?;
    super::array_cast::validate(expr.ty, target)?;
    super::jsonb_cast::validate(expr.ty, target)?;
    validate_timestamp_cast(expr.ty, target)?;
    super::date::validate_cast(expr.ty, target)?;
    super::inet::validate_cast(expr.ty, target)?;
    super::json::validate_cast(expr.ty, target)?;
    super::float8::validate_cast(expr.ty, target)?;
    super::bytea::validate_cast(expr.ty, target)?;
    super::integer::validate_cast(expr.ty, target)?;
    super::oid::validate_cast(expr.ty.string_cast_type(), target.string_cast_type())?;
    super::char_type::validate_cast(expr.ty.string_cast_type(), target.string_cast_type())?;
    super::regproc::validate_cast(expr.ty.string_cast_type(), target.string_cast_type())?;
    super::cstring::validate_cast(expr.ty.string_cast_type(), target.string_cast_type())?;
    if expr.ty == target {
        return Ok(expr);
    }
    if expr.ty == Type::Unknown {
        if let Kind::InferredParameter(parameter) = &expr.kind {
            parameter.coerce(target.base_type())?;
            let expr = Bound {
                ty: target.base_type(),
                ..expr
            };
            return coerce_mode_with_context(expr, target, explicit, context);
        }
        if let Kind::Literal(value) = &expr.kind {
            return Ok(Bound {
                kind: Kind::Literal(cast_context(
                    value.clone(),
                    expr.ty,
                    target,
                    explicit,
                    context.evaluation(),
                )?),
                ty: target,
                label: expr.label,
            });
        }
    }
    Ok(Bound {
        label: expr.label.clone(),
        ty: target,
        kind: Kind::Cast(Box::new(expr), explicit),
    })
}

pub fn boolean_expr(expr: Bound) -> Result<Bound> {
    if ![Type::Bool, Type::Unknown].contains(&expr.ty) {
        return Err(SqlError::new("42804", "boolean expression required"));
    }
    coerce(expr, Type::Bool)
}

pub fn common_type(
    args: Vec<Bound>,
    positions: &[usize],
    context: &str,
    binding: BindingContext,
) -> Result<(Type, Vec<Bound>)> {
    let mut target = Type::Unknown;
    for (position, bound) in positions.iter().zip(&args) {
        target = match (target.numeric_base(), bound.ty.numeric_base()) {
            (Type::Vector(a), Type::Vector(b)) if a.oid == b.oid => {
                Type::Vector(a.with_dimensions(if a.dimensions == b.dimensions {
                    a.dimensions
                } else {
                    None
                }))
            }
            (Type::Halfvec(a), Type::Halfvec(b)) if a.oid == b.oid => {
                Type::Halfvec(a.with_dimensions(if a.dimensions == b.dimensions {
                    a.dimensions
                } else {
                    None
                }))
            }
            (Type::Numeric, Type::Int2 | Type::Int4 | Type::Int8)
            | (Type::Int2 | Type::Int4 | Type::Int8, Type::Numeric) => Type::Numeric,
            (Type::Unknown, t) => t,
            (Type::Float4, Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8)
            | (Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float4) => Type::Float4,
            (Type::Float8, Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8)
            | (Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float8) => {
                Type::Float8
            }
            (a, b)
                if a.base_type() == super::clock_types::INTERVAL
                    && b.base_type() == a.base_type() =>
            {
                if a == b {
                    a
                } else {
                    a.base_type()
                }
            }
            (Type::Timestamp(_), Type::Timestamp(_)) => target,
            (Type::Timetz(_), Type::Timetz(_)) => Type::Timetz(None),
            (Type::Timestamptz(_), Type::Timestamptz(_)) => target,
            (Type::Timestamp(_) | Type::Date, Type::Timestamptz(_))
            | (Type::Timestamptz(_), Type::Timestamp(_) | Type::Date) => Type::Timestamptz(None),
            (Type::Array(a), Type::Array(b)) if a.base() == b.base() => target,
            (
                Type::Array(super::array::Element::Int4),
                Type::Array(super::array::Element::Int8),
            )
            | (
                Type::Array(super::array::Element::Int8),
                Type::Array(super::array::Element::Int4),
            ) => Type::Array(super::array::Element::Int8),
            (a, b) if a.is_bits() && b.is_bits() => {
                if a == b {
                    a
                } else if matches!((a, b), (Type::Bit(_), Type::Bit(_))) {
                    Type::Bit(None)
                } else {
                    Type::Varbit(None)
                }
            }
            (Type::Name, Type::Text) | (Type::Text, Type::Name) => target,
            (Type::Name, Type::Varchar(_)) | (Type::Varchar(_), Type::Name) => Type::Name,
            (Type::Varchar(_), Type::Text | Type::Varchar(_)) | (Type::Text, Type::Varchar(_)) => {
                target
            }
            (Type::Regproc, Type::Oid) | (Type::Oid, Type::Regproc) => target,
            (Type::Regclass, Type::Oid) | (Type::Oid, Type::Regclass) => target,
            (Type::Registered(_), Type::Oid) | (Type::Oid, Type::Registered(_)) => target,
            (Type::Regnamespace, Type::Oid) | (Type::Oid, Type::Regnamespace) => target,
            (Type::Regtype, Type::Oid) | (Type::Oid, Type::Regtype) => target,
            (t, Type::Unknown) => t,
            (Type::Int2 | Type::Int4, Type::Int8) | (Type::Int8, Type::Int2 | Type::Int4) => {
                Type::Int8
            }
            (Type::Int2, Type::Int4) | (Type::Int4, Type::Int2) => Type::Int4,
            (Type::Oid, Type::Int2 | Type::Int4 | Type::Int8)
            | (Type::Int2 | Type::Int4 | Type::Int8, Type::Oid) => Type::Oid,
            (Type::Regproc, Type::Int2 | Type::Int4 | Type::Int8)
            | (Type::Int2 | Type::Int4 | Type::Int8, Type::Regproc) => Type::Regproc,
            (a, b) if a == b => a,
            (a, b) => {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "{context} types {} and {} cannot be matched",
                        a.display_name(),
                        b.display_name()
                    ),
                )
                .at(*position));
            }
        };
    }
    if target == Type::Numeric
        && args
            .first()
            .is_some_and(|first| first.ty.is_numeric() && args.iter().all(|a| a.ty == first.ty))
    {
        target = args[0].ty;
    }
    if target == Type::Unknown {
        target = Type::Text;
    }
    if matches!(
        target,
        Type::Varchar(_)
            | Type::Bit(_)
            | Type::Varbit(_)
            | Type::Timestamp(_)
            | Type::Timestamptz(_)
            | Type::Array(_)
            | Type::Halfvec(_)
            | Type::Vector(_)
    ) && args.iter().any(|arg| arg.ty != target)
    {
        target = target.base_type();
    }
    let coerced = args
        .into_iter()
        .zip(positions)
        .map(|(bound, position)| {
            coerce_with_context(bound, target, binding).map_err(|error| error.at(*position))
        })
        .collect::<Result<_>>()?;
    Ok((target, coerced))
}

pub fn pagination_with_aliases(
    expr: &Expr,
    columns: &[Column],
    clause: &str,
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Bound> {
    let bound = bind_with_aliases(expr, columns, aliases, context)?;
    if ![Type::Int2, Type::Int4, Type::Int8, Type::Unknown].contains(&bound.ty) {
        let name = if bound.ty == Type::Bool {
            "boolean"
        } else {
            bound.ty.name()
        };
        return Err(SqlError::new(
            "42804",
            format!("argument of {clause} must be type bigint, not type {name}"),
        )
        .at(expr.position));
    }
    if let Some(position) = variable_position(expr) {
        return Err(SqlError::new(
            "42P10",
            format!("argument of {clause} must not contain variables"),
        )
        .at(position));
    }
    coerce(bound, Type::Int8).map_err(|error| error.at(expr.position))
}

pub(super) fn variable_position(expr: &Expr) -> Option<usize> {
    match &expr.kind {
        ExprKind::ExpandedField(..)
        | ExprKind::WholeRow(_)
        | ExprKind::Column(..)
        | ExprKind::Attribute(..) => Some(expr.position),
        ExprKind::ArrayProbe(inner, _)
        | ExprKind::InSelect(inner, ..)
        | ExprKind::Cast(inner, ..)
        | ExprKind::ExtractEpoch(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::ReverseNullOrder(inner)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, ..) => variable_position(inner),
        ExprKind::Binary(_, left, right) | ExprKind::ScalarArray(_, left, right, _) => {
            variable_position(left).or_else(|| variable_position(right))
        }
        ExprKind::In(left, args, _) => {
            variable_position(left).or_else(|| args.iter().find_map(variable_position))
        }
        ExprKind::Array(args, _)
        | ExprKind::ArrayRows(_, args)
        | ExprKind::Call(_, args)
        | ExprKind::RoutineCall(_, args)
        | ExprKind::Exists(_, args)
        | ExprKind::Row(args)
        | ExprKind::AtZone(args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => args.iter().find_map(variable_position),
        ExprKind::ScalarSelect(_)
        | ExprKind::Default
        | ExprKind::CurrentTimestamp(_)
        | ExprKind::Literal(..)
        | ExprKind::Parameter(..)
        | ExprKind::InferredParameter(..) => None,
        ExprKind::Case(branches, fallback, test) => {
            test.as_deref().and_then(variable_position).or_else(|| {
                branches
                    .iter()
                    .find_map(|(condition, result)| {
                        variable_position(condition).or_else(|| variable_position(result))
                    })
                    .or_else(|| variable_position(fallback))
            })
        }
    }
}

pub fn bind(expr: &Expr, columns: &[Column]) -> Result<Bound> {
    bind_with_context(expr, columns, BindingContext::default())
}
pub fn bind_with_context(
    expr: &Expr,
    columns: &[Column],
    context: BindingContext,
) -> Result<Bound> {
    bind_depth(expr, columns, 0, None, None, context)
}

pub(super) fn arithmetic(
    op: &str,
    mut a: Bound,
    mut b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    if matches!(a.ty, Type::IntervalModified(_)) {
        a = coerce_with_context(a, super::clock_types::INTERVAL, context)?;
    }
    if matches!(b.ty, Type::IntervalModified(_)) {
        b = coerce_with_context(b, super::clock_types::INTERVAL, context)?;
    }
    if op == "+" && b.ty == Type::Date && temporal::clock(a.ty) {
        std::mem::swap(&mut a, &mut b);
    }
    if matches!(op, "+" | "-") && a.ty == Type::Date && temporal::clock(b.ty) {
        return temporal::combine(a, b, op == "-", position);
    }
    if a.ty == super::money::TYPE || b.ty == super::money::TYPE {
        return super::money::bind_binary(op, a, b, position, context);
    }
    if op == "+" && matches!((a.ty, b.ty), (Type::Timetz(_), Type::Timetz(_))) {
        return Err(SqlError::new("42883","operator does not exist: time with time zone + time with time zone").at(position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
    }
    if op == "+"
        && [a.ty, b.ty]
            .iter()
            .all(|t| t.string_cast_type() == Type::Scalar(super::discovery::Kind::Time))
    {
        return Err(SqlError::new("42725","operator is not unique: time without time zone + time without time zone").at(position).hint("Could not choose a best candidate operator. You might need to add explicit type casts."));
    }
    if matches!(op, "+" | "-" | "*") {
        match (a.ty, b.ty) {
            (Type::Unknown, ty @ (Type::Int2 | Type::Int4 | Type::Int8)) => {
                a = coerce_with_context(a, ty, context)?
            }
            (ty @ (Type::Int2 | Type::Int4 | Type::Int8), Type::Unknown) => {
                b = coerce_with_context(b, ty, context)?
            }
            _ => {}
        }
    }
    use super::clock_types::INTERVAL;
    let factor = |ty: Type| {
        matches!(
            ty.numeric_base(),
            Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Numeric
                | Type::Float4
                | Type::Float8
                | Type::Unknown
        )
    };
    let ty = match (op, a.ty, b.ty) {
        ("+" | "-" | "/" | "%", left, right)
            if super::product::result_type(left, right) == Some(Type::Numeric) =>
        {
            a = coerce_with_context(a, Type::Numeric, context)?;
            b = coerce_with_context(b, Type::Numeric, context)?;
            Type::Numeric
        }
        ("+" | "-" | "/", left, right)
            if [left, right]
                .iter()
                .any(|ty| matches!(ty, Type::Float4 | Type::Float8))
                && super::product::result_type(left, right).is_some() =>
        {
            let ty = super::product::result_type(left, right).unwrap();
            a = coerce_with_context(a, ty, context)?;
            b = coerce_with_context(b, ty, context)?;
            ty
        }
        ("^", left, right) if super::product::result_type(left, right) == Some(Type::Numeric) => {
            a = coerce_with_context(a, Type::Numeric, context)?;
            b = coerce_with_context(b, Type::Numeric, context)?;
            Type::Numeric
        }
        (
            "^",
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Float8 | Type::Unknown,
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Float8 | Type::Unknown,
        ) => {
            a = coerce_with_context(a, Type::Float8, context)?;
            b = coerce_with_context(b, Type::Float8, context)?;
            Type::Float8
        }
        ("-", Type::PgLsn, Type::PgLsn | Type::Unknown) | ("-", Type::Unknown, Type::PgLsn) => {
            a = coerce_with_context(a, Type::PgLsn, context)?;
            b = coerce_with_context(b, Type::PgLsn, context)?;
            Type::Numeric
        }
        ("+" | "-", Type::PgLsn, ty)
            if ty.is_numeric()
                || matches!(ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown) =>
        {
            b = coerce_with_context(b, Type::Numeric, context)?;
            Type::PgLsn
        }
        ("+", ty, Type::PgLsn)
            if ty.is_numeric()
                || matches!(ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown) =>
        {
            a = coerce_with_context(a, Type::Numeric, context)?;
            Type::PgLsn
        }
        ("-", Type::Date, Type::Date) => Type::Int4,
        ("+" | "-", Type::Date, Type::Int2 | Type::Int4)
        | ("+", Type::Int2 | Type::Int4, Type::Date) => Type::Date,
        ("%", Type::Unknown, ty @ (Type::Int2 | Type::Int4 | Type::Int8))
        | ("%", ty @ (Type::Int2 | Type::Int4 | Type::Int8), Type::Unknown) => {
            a = coerce_with_context(a, ty, context)?;
            b = coerce_with_context(b, ty, context)?;
            ty
        }
        (
            "+" | "/" | "-" | "*" | "%",
            left @ (Type::Int2 | Type::Int4 | Type::Int8),
            right @ (Type::Int2 | Type::Int4 | Type::Int8),
        ) => {
            if left == Type::Int8 || right == Type::Int8 {
                Type::Int8
            } else if left == Type::Int4 || right == Type::Int4 {
                Type::Int4
            } else {
                Type::Int2
            }
        }
        (
            "-",
            Type::Timestamp(_) | Type::Timestamptz(_),
            Type::Timestamp(_) | Type::Timestamptz(_),
        ) => Type::Scalar(super::discovery::Kind::Interval),
        ("+" | "-", INTERVAL, INTERVAL | Type::Unknown) | ("+" | "-", Type::Unknown, INTERVAL) => {
            a = coerce_with_context(a, INTERVAL, context)?;
            b = coerce_with_context(b, INTERVAL, context)?;
            INTERVAL
        }
        ("*" | "/", INTERVAL, ty) if factor(ty) => {
            b = coerce_with_context(b, Type::Float8, context)?;
            INTERVAL
        }
        ("*", ty, INTERVAL) if factor(ty) => {
            a = coerce_with_context(a, Type::Float8, context)?;
            INTERVAL
        }
        ("*", left, right) => {
            let ty = super::product::result_type(left, right).ok_or_else(|| {
                SqlError::new("0A000", "unsupported multiplication operands").at(position)
            })?;
            a = coerce_with_context(a, ty, context)?;
            b = coerce_with_context(b, ty, context)?;
            ty
        }
        ("+" | "-", Type::Timestamptz(_), INTERVAL) | ("+", INTERVAL, Type::Timestamptz(_)) => {
            Type::Timestamptz(None)
        }
        ("+" | "-", Type::Date | Type::Timestamp(_), INTERVAL)
        | ("+", INTERVAL, Type::Date | Type::Timestamp(_)) => Type::Timestamp(None),
        ("+" | "-", Type::Timetz(_), INTERVAL) | ("+", INTERVAL, Type::Timetz(_)) => {
            Type::Timetz(None)
        }
        (
            "+" | "-",
            Type::TimeModified(_) | Type::Scalar(super::discovery::Kind::Time),
            INTERVAL,
        )
        | ("+", INTERVAL, Type::TimeModified(_) | Type::Scalar(super::discovery::Kind::Time)) => {
            Type::Scalar(super::discovery::Kind::Time)
        }
        _ => {
            return Err(SqlError::new("0A000", "unsupported arithmetic operands").at(position));
        }
    };
    Ok(Bound {
        kind: Kind::Binary(op.to_owned(), Box::new(a), Box::new(b)),
        ty,
        label: "?column?".into(),
    })
}

pub(super) fn comparison(
    op: &str,
    mut a: Bound,
    mut b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    if !matches!(
        op,
        "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "is distinct from" | "is not distinct from"
    ) {
        return Err(SqlError::new(
            "42883",
            format!(
                "operator does not exist: {} {op} {}",
                a.ty.display_name(),
                b.ty.display_name()
            ),
        )
        .at(position));
    }
    if a.ty == Type::Record || b.ty == Type::Record {
        return super::record::bind_comparison(op, a, b, position, context);
    }
    for ty in [a.ty, b.ty] {
        if ty == super::txid::XID {
            if matches!(op, "=" | "<>" | "!=") {
                continue;
            }
            return Err(SqlError::new("42883",format!("operator does not exist: xid {op} xid")).at(position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
        }
        if ty == Type::Scalar(super::discovery::Kind::Path)
            && matches!(op, "=" | "<" | ">" | "<=" | ">=")
        {
            continue;
        }
        if !matches!(
            ty,
            Type::Scalar(
                super::discovery::Kind::Bpchar
                    | super::discovery::Kind::Interval
                    | super::discovery::Kind::OidVector
                    | super::discovery::Kind::Money
                    | super::discovery::Kind::Cidr
            )
        ) {
            super::array_cast::require_concrete(ty)?;
        }
    }
    super::json::no_operator(a.ty, b.ty, op, position)?;
    if a.ty == Type::PgNodeTree || b.ty == Type::PgNodeTree {
        return Err(SqlError::new(
            "42883",
            "operator does not exist for pg_node_tree",
        ));
    }
    if a.ty == Type::Cstring || b.ty == Type::Cstring {
        return Err(SqlError::new(
            "42883",
            "operator does not exist for cstring",
        ));
    }
    let comparison_type = |ty: Type| {
        if matches!(ty, Type::Domain(super::domains::Domain::UserVarchar(_))) {
            Type::Text
        } else {
            ty.string_cast_type()
        }
    };
    let target = match (comparison_type(a.ty), comparison_type(b.ty)) {
        (
            Type::Regtype,
            Type::Regtype | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown,
        )
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown, Type::Regtype) => {
            Type::Oid
        }
        (
            Type::Registered(_),
            Type::Registered(_) | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8,
        )
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8, Type::Registered(_)) => Type::Oid,
        (Type::Regnamespace, Type::Oid | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8, Type::Regnamespace) => Type::Oid,
        (Type::Regclass, Type::Regclass | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8, Type::Regclass) => Type::Oid,
        (
            Type::Regproc,
            Type::Regproc | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown,
        )
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown, Type::Regproc) => {
            Type::Oid
        }
        (Type::Timestamp(_), Type::Timestamp(_) | Type::Date)
        | (Type::Date, Type::Timestamp(_)) => Type::Timestamp(None),
        (Type::Timestamptz(_), Type::Timestamptz(_))
        | (Type::Timestamp(_) | Type::Date, Type::Timestamptz(_))
        | (Type::Timestamptz(_), Type::Timestamp(_) | Type::Date) => Type::Timestamptz(None),
        (Type::Array(a), Type::Array(b)) if a.base() == b.base() => Type::Array(a.base()),
        (Type::Array(_), Type::Array(_)) => {
            return Err(SqlError::new("42883", format!("operator does not exist: {} {op} {}", a.ty.display_name(), b.ty.display_name()))
                            .at(position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
        }
        (Type::Numeric, Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Int2 | Type::Int4 | Type::Int8, Type::Numeric) => Type::Numeric,
        (Type::Float4, Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float4) => Type::Float8,
        (Type::Float8, Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float8) => {
            Type::Float8
        }
        (x, y) if x.is_bits() && y.is_bits() => Type::Varbit(None),
        (Type::Unknown, Type::Unknown) => Type::Text,
        (Type::Halfvec(a), Type::Halfvec(b)) if a.oid == b.oid => {
            Type::Halfvec(a.with_dimensions(None))
        }
        (Type::Vector(a), Type::Vector(b)) if a.oid == b.oid => {
            Type::Vector(a.with_dimensions(None))
        }
        (Type::Name, Type::Text) | (Type::Text, Type::Name) => Type::Text,
        (Type::Scalar(super::discovery::Kind::Bpchar), Type::Text)
        | (Type::Text, Type::Scalar(super::discovery::Kind::Bpchar)) => Type::Text,
        (Type::Char, Type::Text) | (Type::Text, Type::Char) => Type::Text,
        (Type::Char, Type::Name) | (Type::Name, Type::Char) => Type::Text,
        (Type::Unknown, t) | (t, Type::Unknown) => t.base_type(),
        (Type::Int2 | Type::Int4, Type::Int8) | (Type::Int8, Type::Int2 | Type::Int4) => Type::Int8,
        (Type::Int2, Type::Int4) | (Type::Int4, Type::Int2) => Type::Int4,
        (Type::Oid, Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Int2 | Type::Int4 | Type::Int8, Type::Oid) => Type::Oid,
        (a, b) if a == b => a,
        _ => {
            return Err(SqlError::new(
                "42883",
                "operator does not exist for these types",
            ));
        }
    };
    // Preserve typed integer constants for cross-width comparisons.
    // Two variable expressions still need a common join key type.
    let constant = |e: &Bound| {
        matches!(e.kind, Kind::Literal(Value::Integer(_)))
            || matches!(&e.kind,Kind::Cast(inner,_) if matches!(inner.kind,Kind::Literal(Value::Integer(_))))
    };
    let integer_pair = (constant(&a) || constant(&b))
        && [a.ty, b.ty]
            .into_iter()
            .all(|ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8));
    if !mixed_datetime(a.ty, b.ty) && !integer_pair {
        a = coerce_with_context(a, target, context)?;
        b = coerce_with_context(b, target, context)?;
    }
    Ok(Bound {
        kind: Kind::Binary(op.into(), Box::new(a), Box::new(b)),
        ty: Type::Bool,
        label: "?column?".into(),
    })
}

pub fn bind_with_aliases(
    expr: &Expr,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Bound> {
    bind_depth(expr, columns, 0, None, Some(aliases), context)
}
pub fn join_condition(
    expr: &Expr,
    columns: &[Column],
    inaccessible: &BTreeSet<String>,
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Bound> {
    let bound = bind_depth(expr, columns, 0, Some(inaccessible), Some(aliases), context)?;
    if ![Type::Bool, Type::Unknown].contains(&bound.ty) {
        return Err(SqlError::new(
            "42804",
            format!(
                "argument of JOIN/ON must be type boolean, not type {}",
                bound.ty.display_name()
            ),
        )
        .at(expr.position));
    }
    coerce(bound, Type::Bool).map_err(|error| error.at(expr.position))
}
fn preserves_label(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::CurrentTimestamp(_)
        | ExprKind::Attribute(..)
        | ExprKind::Array(..)
        | ExprKind::Column(..)
        | ExprKind::Call(..)
        | ExprKind::RoutineCall(..)
        | ExprKind::Field(..)
        | ExprKind::Exists(..)
        | ExprKind::Row(..)
        | ExprKind::AtZone(..)
        | ExprKind::Coalesce(..)
        | ExprKind::NullIf(..)
        | ExprKind::MinMax(..) => true,
        ExprKind::Cast(inner, ..) => preserves_label(inner),
        ExprKind::Binary(op, left, _) if op == "[]" => preserves_label(left),
        ExprKind::Case(_, fallback, _) => preserves_label(fallback),
        _ => false,
    }
}
fn array_eq(
    args: &[Expr],
    position: usize,
    context: BindingContext,
    child: impl Fn(&Expr) -> Result<Bound>,
) -> Result<Bound> {
    let a = child(&args[0])?;
    let b = child(&args[1])?;
    let ty = a.ty.domain_base();
    if !matches!(ty, Type::Array(_)) || ty != b.ty.domain_base() {
        return Err(
            SqlError::new("42883", "array_eq requires two arrays of the same type").at(position),
        );
    }
    let mut result = comparison(
        "=",
        coerce_with_context(a, ty, context)?,
        coerce_with_context(b, ty, context)?,
        position,
        context,
    )?;
    result.label = "array_eq".into();
    Ok(result)
}
fn floor(input: Bound, position: usize) -> Result<Bound> {
    if input.ty.is_numeric() {
        return super::numeric::rounding::Op::Floor.bind("floor", vec![input]);
    }
    if !matches!(input.ty, Type::Float8 | Type::Float4 | Type::Unknown) {
        return Err(SqlError::new("0A000", "floor supports double precision").at(position));
    }
    Ok(Bound {
        kind: Kind::Floor(Box::new(coerce(input, Type::Float8)?)),
        ty: Type::Float8,
        label: "floor".into(),
    })
}

fn bind_depth(
    expr: &Expr,
    columns: &[Column],
    depth: usize,
    inaccessible: Option<&BTreeSet<String>>,
    aliases: Option<&BTreeMap<String, String>>,
    context: BindingContext,
) -> Result<Bound> {
    if depth > 64 {
        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
    }
    // Long boolean chains should not retain a full scalar frame per term.
    if let ExprKind::Binary(op, left, right) = &expr.kind {
        if matches!(op.as_str(), "and" | "or") {
            let operand = |expr: &Expr| {
                boolean_expr(bind_depth(
                    expr,
                    columns,
                    depth + 1,
                    inaccessible,
                    aliases,
                    context,
                )?)
                .map(Box::new)
            };
            return Ok(Bound {
                kind: Kind::Binary(op.clone(), operand(left)?, operand(right)?),
                ty: Type::Bool,
                label: "?column?".into(),
            });
        }
    }
    // Nested records need only their fields. Keep the full scalar binder off this path.
    if let ExprKind::Row(args) = &expr.kind {
        super::record::check_width(args.len())?;
        let mut fields = Vec::with_capacity(args.len());
        for field in args {
            fields.push(bind_depth(
                field,
                columns,
                depth + 1,
                inaccessible,
                aliases,
                context,
            )?);
        }
        return Ok(Bound {
            kind: Kind::Row(fields),
            ty: Type::Record,
            label: "row".into(),
        });
    }
    // Bind left-associative chains before entering the large scalar dispatch frame.
    let left = match &expr.kind {
        ExprKind::Binary(_, a, _) => Some(bind_depth(
            a,
            columns,
            depth + 1,
            inaccessible,
            aliases,
            context,
        )?),
        _ => None,
    };
    bind_scalar(expr, columns, depth, inaccessible, aliases, context, left)
}

fn bind_scalar(
    expr: &Expr,
    columns: &[Column],
    depth: usize,
    inaccessible: Option<&BTreeSet<String>>,
    aliases: Option<&BTreeMap<String, String>>,
    context: BindingContext,
    left: Option<Bound>,
) -> Result<Bound> {
    let child = |e: &Expr| bind_depth(e, columns, depth + 1, inaccessible, aliases, context);
    let coerce = |expr, target| coerce_with_context(expr, target, context);
    let coerce_mode =
        |expr, target, explicit| coerce_mode_with_context(expr, target, explicit, context);
    if let ExprKind::Call(name, args) = &expr.kind {
        if let [arg] = args.as_slice() {
            if let Some(property) = super::geometry::lines::axis(name) {
                let input = child(arg)?;
                if input.ty == Type::Scalar(super::discovery::Kind::Line)
                    || name.starts_with("line_") && input.ty == Type::Unknown
                {
                    return Ok(Bound {
                        kind: Kind::GeometryProperty(
                            property,
                            Box::new(coerce(input, Type::Scalar(super::discovery::Kind::Line))?),
                        ),
                        ty: Type::Bool,
                        label: if name.starts_with("\0prefix.") {
                            "?column?".into()
                        } else {
                            name.clone()
                        },
                    });
                }
            }
        }
    }
    let (kind, ty, label) = match &expr.kind {
        ExprKind::Default => {
            return Err(
                SqlError::new("42601", "DEFAULT is not allowed in this context").at(expr.position),
            );
        }
        ExprKind::InferredParameter(number, context) => {
            return context.reference(*number, expr.position);
        }
        ExprKind::Parameter(index, ty) => {
            let ty = ty.ok_or_else(|| {
                SqlError::new("42P02", format!("there is no parameter ${index}")).at(expr.position)
            })?;
            (Kind::Parameter(index - 1), ty, "?column?".into())
        }
        ExprKind::Literal(value, ty) => (Kind::Literal(value.clone()), *ty, "?column?".into()),
        ExprKind::CurrentTimestamp(precision) => (
            Kind::TransactionTimestamp(*precision),
            Type::Timestamptz(*precision),
            "current_timestamp".into(),
        ),
        ExprKind::ExtractEpoch(inner) => {
            let input = child(inner)?;
            if matches!(
                input.ty.string_cast_type(),
                Type::Date
                    | Type::Timestamptz(_)
                    | Type::Timestamp(_)
                    | Type::Scalar(super::discovery::Kind::Time)
                    | Type::Timetz(_)
            ) {
                let unit = Bound {
                    kind: Kind::Literal(Value::Text("epoch".into())),
                    ty: Type::Text,
                    label: "epoch".into(),
                };
                return Ok(Bound {
                    kind: Kind::TimePart(vec![unit, input], false),
                    ty: Type::Numeric,
                    label: "extract".into(),
                });
            }
            if input.ty.base_type() != Type::Scalar(super::discovery::Kind::Interval) {
                return Err(
                    SqlError::new("0A000", "EXTRACT EPOCH requires an interval").at(expr.position)
                );
            }
            (
                Kind::ExtractEpoch(Box::new(input)),
                Type::Numeric,
                "extract".into(),
            )
        }
        ExprKind::ReverseNullOrder(_) => {
            return Err(SqlError::new(
                "0A000",
                "unsupported NULLS ordering in this expression",
            ));
        }
        ExprKind::BitNot(inner) => {
            let input = child(inner)?;
            if input.ty.is_bits() {
                return super::bits::bind("~", vec![input], expr.position, context);
            }
            if !matches!(input.ty, Type::Int2 | Type::Int4 | Type::Int8) {
                if super::network::accepts(input.ty) {
                    return super::network::call("~", vec![input], expr.position);
                }
                return super::mac::bind_unary(None, input, "?column?", expr.position);
            }
            let ty = input.ty;
            (Kind::IntegerNot(Box::new(input)), ty, "?column?".into())
        }
        ExprKind::UnaryPlus(inner) | ExprKind::UnaryMinus(inner) => {
            let negative = matches!(expr.kind, ExprKind::UnaryMinus(_));
            let mut bound = child(inner)?;
            if bound.ty == Type::Unknown {
                if negative {
                    return Err(SqlError::new("42725", "operator is not unique: - unknown")
                        .at(expr.position).hint("Could not choose a best candidate operator. You might need to add explicit type casts."));
                }
                bound = coerce(bound, Type::Float8)?;
            }
            let ty = if matches!(bound.ty, Type::IntervalModified(_)) {
                super::clock_types::INTERVAL
            } else {
                bound.ty
            };
            let supported = matches!(
                ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Float4
                    | Type::Float8
                    | Type::Numeric
                    | Type::NumericModified { .. }
            ) || (negative && ty == super::clock_types::INTERVAL);
            if !supported {
                return Err(SqlError::new("42883", format!("operator does not exist: {} {}", if negative { "-" } else { "+" }, ty.display_name()))
                    .at(expr.position).hint("No operator matches the given name and argument type. You might need to add an explicit type cast."));
            }
            let kind = if negative {
                Kind::UnaryMinus(Box::new(bound))
            } else {
                Kind::UnaryPlus(Box::new(bound))
            };
            (kind, ty.numeric_base(), "?column?".into())
        }
        ExprKind::Attribute(qualifier, attribute, expected) => {
            let (index, column) = columns
                .iter()
                .enumerate()
                .filter(|(_, column)| column.qualifier.as_deref() == Some(qualifier))
                .nth(*attribute)
                .ok_or_else(|| SqlError::new("42703", "stored view attribute no longer exists"))?;
            if column.ty != *expected {
                return Err(SqlError::new("0A000", "stored view attribute type changed"));
            }
            (Kind::Column(index), column.ty, column.name.clone())
        }
        ExprKind::Column(_, name)
        | ExprKind::WholeRow(name)
        | ExprKind::ExpandedField(name, ..) => {
            let whole = !matches!(expr.kind, ExprKind::Column(..));
            let qualifier = match &expr.kind {
                ExprKind::Column(q, _) => q.as_ref(),
                _ => Some(name),
            };
            if let Some(qualifier) = qualifier {
                if context.ambiguous_excluded && qualifier == "excluded" {
                    return Err(SqlError::new(
                        "42P09",
                        r#"table reference "excluded" is ambiguous"#,
                    )
                    .at(expr.position));
                }
                if !columns
                    .iter()
                    .any(|column| column.qualifier.as_ref() == Some(qualifier))
                {
                    let error = if let Some(alias) = aliases.and_then(|names| names.get(qualifier))
                    {
                        SqlError::new(
                            "42P01",
                            format!(
                                "invalid reference to FROM-clause entry for table \"{qualifier}\""
                            ),
                        )
                        .hint(format!(
                            "Perhaps you meant to reference the table alias \"{alias}\"."
                        ))
                    } else if inaccessible.is_some_and(|names| names.contains(qualifier)) {
                        SqlError::new("42P01", format!("invalid reference to FROM-clause entry for table \"{qualifier}\""))
                            .detail(format!("There is an entry for table \"{qualifier}\", but it cannot be referenced from this part of the query."))
                    } else {
                        SqlError::new(
                            "42P01",
                            format!("missing FROM-clause entry for table \"{qualifier}\""),
                        )
                    };
                    return Err(error.at(expr.position));
                }
            }
            let matches: Vec<_> = columns
                .iter()
                .enumerate()
                .filter(|(index, c)| {
                    !whole
                        && c.name == *name
                        && (qualifier.is_some()
                            || context
                                .visible_columns
                                .is_none_or(|visible| visible.contains(index)))
                        && qualifier.is_none_or(|q| c.qualifier.as_ref() == Some(q))
                })
                .collect();
            let local = context
                .local_variables
                .iter()
                .enumerate()
                .find(|(_, column)| qualifier.is_none() && column.name == *name);
            if matches.len() > 1 || !matches.is_empty() && local.is_some() {
                return Err(SqlError::new(
                    "42702",
                    format!("column reference \"{name}\" is ambiguous"),
                )
                .at(expr.position));
            }
            let Some((index, column)) = matches.first() else {
                if let Some((slot, column)) = local {
                    return Ok(Bound {
                        kind: Kind::Parameter(slot),
                        ty: column.ty,
                        label: name.clone(),
                    });
                }
                // An unqualified name resolves to a column before a range variable.
                if whole || qualifier.is_none() {
                    let fields: Vec<_> = columns
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| {
                            c.qualifier.as_ref() == Some(name)
                                && !matches!(
                                    c.name.as_str(),
                                    "ctid" | "tableoid" | "xmin" | "xmax" | "cmin" | "cmax"
                                )
                        })
                        .map(|(index, c)| Bound {
                            ty: c.ty,
                            label: c.name.clone(),
                            kind: Kind::Column(index),
                        })
                        .collect();
                    let fields = if !fields.is_empty() && !context.conflict_order.is_empty() {
                        context
                            .conflict_order
                            .iter()
                            .map(|&slot| {
                                fields.get(slot).cloned().ok_or_else(|| {
                                    SqlError::new("XX000", "invalid routed conflict record layout")
                                })
                            })
                            .collect::<Result<Vec<_>>>()?
                    } else {
                        fields
                    };
                    if let ExprKind::ExpandedField(_, index, width) = expr.kind {
                        if fields.len() != width {
                            return Err(SqlError::new(
                                "42601",
                                "number of columns does not match number of values",
                            )
                            .at(expr.position));
                        }
                        return Ok(fields[index].clone());
                    }
                    if let [
                        Bound {
                            kind: Kind::Column(i),
                            ty,
                            ..
                        },
                    ] = fields.as_slice()
                    {
                        if context.scalar_sources.contains(i) {
                            return Ok(Bound {
                                ty: *ty,
                                label: name.clone(),
                                kind: Kind::Column(*i),
                            });
                        }
                    }
                    if !fields.is_empty() {
                        super::record::check_width(fields.len())?;
                        return Ok(Bound {
                            ty: Type::Record,
                            label: name.clone(),
                            kind: Kind::Row(fields),
                        });
                    }
                }
                return Err(column_hint::missing(
                    columns,
                    context.visible_columns,
                    qualifier.map(String::as_str),
                    name,
                )
                .at(expr.position));
            };
            (Kind::Column(*index), column.ty, name.clone())
        }
        ExprKind::Cast(inner, target, cast_position, type_label) => {
            let input = if let (ExprKind::Array(..), Type::Array(element)) = (&inner.kind, target) {
                let mut directed = inner.as_ref().clone();
                super::array_constructor::set_target(&mut directed, *element);
                child(&directed)?
            } else {
                child(inner)?
            };
            let original_unknown =
                input.ty == Type::Unknown && !matches!(input.kind, Kind::Field(..));
            let label = if let Some(
                name @ ("current_date" | "localtime" | "localtimestamp" | "current_time"),
            ) = type_label
                .as_deref()
                .filter(|_| matches!(inner.kind, ExprKind::CurrentTimestamp(_)))
            {
                name.into()
            } else if preserves_label(inner) {
                input.label.clone()
            } else {
                type_label.clone().unwrap_or_else(|| target.name().into())
            };
            let mut result =
                coerce_mode_with_context(input, *target, true, context).map_err(|error| {
                    if original_unknown {
                        error.at(inner.position)
                    } else if error.code == "42846" {
                        error.at(cast_position.unwrap_or(expr.position))
                    } else {
                        error
                    }
                })?;
            result.label = label;
            return Ok(result);
        }
        ExprKind::Not(inner) => (
            Kind::Not(Box::new(boolean_expr(child(inner)?)?)),
            Type::Bool,
            "?column?".into(),
        ),
        ExprKind::Is(inner, value, negate, null_test) => (
            Kind::Is(
                Box::new(if *null_test {
                    child(inner)?
                } else {
                    boolean_expr(child(inner)?)?
                }),
                *value,
                *negate,
            ),
            Type::Bool,
            "?column?".into(),
        ),
        ExprKind::Binary(op, lhs, b) => {
            let composite = matches!(lhs.kind, ExprKind::WholeRow(_))
                || matches!(b.kind, ExprKind::WholeRow(_));
            let mut a = left.expect("binary left operand bound at entry");
            if let Some(registry) = context.routines.filter(|r| {
                if r.temporary_operators {
                    op.starts_with("pg_temp.")
                } else {
                    op.starts_with("public.") || context.search_path.public_visible(None)
                }
            }) {
                let name = op
                    .strip_prefix("public.")
                    .or_else(|| op.strip_prefix("pg_temp."))
                    .unwrap_or(op);
                if !matches!(op.as_str(), "=" | "<>" | "!=")
                    && registry
                        .operators
                        .values()
                        .any(|o| o.name == name && o.code != 0)
                {
                    return super::operator::bind(name, vec![a, child(b)?], context);
                }
            }
            if a.ty == super::geometry::spatial::POINT
                && matches!(
                    op.as_str(),
                    "+" | "-" | "*" | "/" | "<>" | "!=" | "?-" | "?|" | "##"
                )
            {
                return super::geometry::spatial::bind_op(op, a, child(b)?, expr.position);
            }
            if op == "overlaps" {
                return temporal::bind(a, child(b)?, expr.position, context);
            }
            if op == "unnest_prefix" {
                let ty = Type::Array(super::array::Element::Text);
                let b = coerce(child(b)?, ty)?;
                return Ok(Bound {
                    kind: Kind::Binary(op.clone(), Box::new(a), Box::new(b)),
                    ty,
                    label: "array".into(),
                });
            }
            if op == "[]"
                && matches!(
                    a.ty,
                    super::geometry::spatial::POINT | super::geometry::spatial::BOX
                )
            {
                return super::geometry::spatial::bind_op(op, a, child(b)?, expr.position);
            }
            if op == "[]" {
                let element = match a.ty.domain_base() {
                    Type::Array(element) => element.ty(),
                    Type::AclArray => Type::AclItem,
                    ty => super::discovery::vector_element(ty)
                        .ok_or_else(|| {
                            SqlError::new("42804", "cannot subscript a non-array type")
                                .at(expr.position)
                        })?
                        .ty(),
                };
                let index = child(b)?;
                if !matches!(
                    index.ty,
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown
                ) {
                    return Err(
                        SqlError::new("42804", "array subscript must have type integer")
                            .at(b.position),
                    );
                }
                return Ok(Bound {
                    label: a.label.clone(),
                    kind: Kind::Binary(
                        op.clone(),
                        Box::new(a),
                        Box::new(coerce(index, Type::Int4)?),
                    ),
                    ty: element,
                });
            }
            let b_expr = b;
            if super::network::accepts(a.ty)
                && matches!(
                    op.as_str(),
                    "<<" | ">>"
                        | ">>="
                        | "<<="
                        | "&&"
                        | "&"
                        | "|"
                        | "+"
                        | "-"
                        | "="
                        | "<>"
                        | "!="
                        | "<"
                        | "<="
                        | ">"
                        | ">="
                )
            {
                return super::network::bind(op, a, child(b)?);
            }
            if a.ty == Type::Scalar(super::discovery::Kind::Box)
                && matches!(op.as_str(), "=" | "<" | ">" | "<=" | ">=")
            {
                return super::geometry::polygon::bind_op(op, a, child(b_expr)?, expr.position);
            }
            if a.ty.is_bits() && matches!(op.as_str(), "<<" | ">>") {
                return super::bits::bind(op, vec![a, child(b_expr)?], expr.position, context);
            }
            let mut b = child(b_expr)?;
            if super::geometry::path::accepts(op, a.ty, b.ty) {
                return super::geometry::path::bind_op(op, a, b, expr.position);
            }
            if let Some(ty) = super::geometry::lines::result(op, a.ty, b.ty) {
                return super::geometry::lines::binary(op, a, b, ty, "?column?");
            }
            if let Some(ty) = super::geometry::segment::signature(op, a.ty, b.ty) {
                return Ok(Bound {
                    ty,
                    label: "?column?".into(),
                    kind: Kind::Binary(op.clone(), Box::new(a), Box::new(b)),
                });
            }
            if op == "#" && a.ty == super::geometry::segment::LSEG {
                return Err(SqlError::new("42883",format!("operator does not exist: lseg # {}",b.ty.display_name())).at(expr.position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
            }
            if super::geometry::circle::candidate(op, a.ty)
                && [a.ty, b.ty].contains(&Type::Scalar(super::discovery::Kind::Circle))
            {
                return super::geometry::circle::bind_relation(op, a, b, expr.position);
            }
            if super::geometry::polygon::region(a.ty)
                && matches!(
                    op.as_str(),
                    "<<" | ">>"
                        | "&<"
                        | "&>"
                        | "&<|"
                        | "|&>"
                        | "&&"
                        | "~="
                        | "<<|"
                        | "|>>"
                        | "<@"
                        | "@>"
                        | "<->"
                )
            {
                return super::geometry::polygon::bind_op(op, a, b, expr.position);
            }
            if matches!(op.as_str(), "&&" | "||" | "<->") && [a.ty, b.ty].contains(&Type::TsQuery) {
                return super::tsvector::edit::bind(op, vec![a, b], expr.position);
            }
            if matches!(op.as_str(), "=" | "<>" | "!=")
                && (matches!(a.ty, Type::Base(_)) || matches!(b.ty, Type::Base(_)))
            {
                return super::operator::base_comparison(op, a, b, context, expr.position);
            }
            if let Some(operation) = super::int4range::multirange::predicate(op).filter(|_| {
                [a.ty.domain_base(), b.ty.domain_base()].contains(&Type::Int4MultiRange)
            }) {
                return operation.bind(a, b).map_err(|e| e.at(expr.position));
            }
            if let Some(operation) = super::ranges::calls::Op::operator(op).filter(|_| {
                [a.ty, b.ty].into_iter().any(|ty| {
                    matches!(ty, Type::MultiRange(_)) || super::ranges::calls::subtype(ty).is_some()
                })
            }) {
                return operation
                    .bind_operator(a, b, context)
                    .map_err(|e| e.at(expr.position));
            }
            if op == "-|-" {
                return Err(
                    SqlError::new("42883", "range adjacency requires matching ranges")
                        .at(expr.position),
                );
            }
            if matches!(op.as_str(), "<<" | ">>") {
                if a.ty == super::geometry::spatial::POINT
                    || b.ty == super::geometry::spatial::POINT
                {
                    return super::geometry::spatial::bind_op(op, a, b, expr.position);
                }
                if !matches!(b.ty, Type::Int2 | Type::Int4 | Type::Unknown)
                    || !matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8)
                {
                    return Err(
                        SqlError::new("42883", "integer shift requires an integer count")
                            .at(expr.position),
                    );
                }
                return Ok(Bound {
                    ty: a.ty,
                    kind: Kind::Binary(
                        op.clone(),
                        Box::new(a),
                        Box::new(coerce_with_context(b, Type::Int4, context)?),
                    ),
                    label: "?column?".into(),
                });
            }
            if matches!(op.as_str(), "+" | "-" | "/" | "%" | "*" | "^") {
                if op == "+" && super::network::accepts(b.ty) {
                    return super::network::bind(op, a, b);
                }
                return arithmetic(op, a, b, expr.position, context);
            }
            if matches!(op.as_str(), "@@" | "|" | "&" | "#") {
                if op != "@@" && (a.ty.is_bits() || b.ty.is_bits()) {
                    return super::bits::bind(op, vec![a, b], expr.position, context);
                }
                if op == "#"
                    || (op != "@@"
                        && [a.ty, b.ty]
                            .iter()
                            .any(|t| matches!(t, Type::Int2 | Type::Int4 | Type::Int8)))
                {
                    return super::integer::bind_bitwise(op, a, b, expr.position, context);
                }
                if op != "@@" && (a.ty.is_mac() || b.ty.is_mac()) {
                    return super::mac::bind_binary(op, a, b, expr.position);
                }
                return super::tsvector::matching::binary(op, a, b, expr.position);
            }
            if op == "->>" || (op == "->" && matches!(a.ty, Type::Json | Type::Jsonb)) {
                let key = match (a.ty, b.ty) {
                    (Type::Json | Type::Jsonb, Type::Text | Type::Varchar(_) | Type::Unknown) => {
                        Type::Text
                    }
                    (Type::Json | Type::Jsonb, Type::Int2 | Type::Int4) => Type::Int4,
                    (Type::Unknown, Type::Unknown | Type::Text | Type::Varchar(_) | Type::Int4) => {
                        return Err(
                            SqlError::new("42725", "operator ->> is not unique").at(expr.position)
                        );
                    }
                    _ => {
                        return Err(SqlError::new(
                            "42883",
                            "operator does not exist for these types",
                        )
                        .at(expr.position));
                    }
                };
                let ty = if op == "->>" { Type::Text } else { a.ty };
                return Ok(Bound {
                    kind: Kind::Binary(
                        op.clone(),
                        Box::new(a),
                        Box::new(coerce_with_context(b, key, context)?),
                    ),
                    ty,
                    label: "?column?".into(),
                });
            }
            if op == "<<=" {
                if ![a.ty, b.ty]
                    .iter()
                    .all(|ty| matches!(ty, Type::Inet | Type::Unknown))
                {
                    return Err(SqlError::new(
                        "42883",
                        "network containment requires inet operands",
                    )
                    .at(expr.position));
                }
                a = coerce_with_context(a, Type::Inet, context)?;
                b = coerce_with_context(b, Type::Inet, context)?;
            } else if matches!(op.as_str(), "~<~" | "~>~" | "~<=~" | "~>=~" | "^@")
                && [a.ty, b.ty].into_iter().all(|ty| {
                    matches!(
                        ty,
                        Type::Text | Type::Unknown | Type::Varchar(_) | Type::Collated(_)
                    )
                })
            {
                a = coerce_with_context(a, Type::Text, context)?;
                b = coerce_with_context(b, Type::Text, context)?;
            } else if op == "~~"
                && [a.ty, b.ty].contains(&Type::Bytea)
                && [a.ty, b.ty]
                    .iter()
                    .all(|ty| matches!(ty, Type::Bytea | Type::Unknown))
            {
                a = coerce_with_context(a, Type::Bytea, context)?;
                b = coerce_with_context(b, Type::Bytea, context)?;
            } else if matches!(op.as_str(), "~~" | "~~*")
                && a.ty.base_type() == Type::Scalar(super::discovery::Kind::Bpchar)
                && matches!(
                    b.ty,
                    Type::Text | Type::Collated(_) | Type::Varchar(_) | Type::Unknown
                )
            {
                // bpchar LIKE matches the padded datum. Casting to text would trim it.
                b = coerce_with_context(b, Type::Text, context)?;
            } else if matches!(op.as_str(), "~~" | "~~*" | "~" | "!~" | "~*" | "!~*") {
                if ![a.ty, b.ty].iter().all(|ty| {
                    matches!(
                        ty,
                        Type::Text | Type::Collated(_) | Type::Varchar(_) | Type::Unknown
                    ) || *ty == Type::Name
                }) {
                    if matches!(op.as_str(), "~" | "!~" | "~*" | "!~*") {
                        return Err(SqlError::new("42883", format!("operator does not exist: {} {op} {}", a.ty.display_name(), b.ty.display_name()))
                            .at(expr.position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
                    }
                    return Err(
                        SqlError::new("42883", "operator does not exist for these types")
                            .at(expr.position),
                    );
                }
                let locale = if matches!(b.ty, Type::Collated(_)) {
                    b.ty
                } else {
                    a.ty
                };
                // name ~ text has its own operator. Preserve the name key.
                if !matches!(op.as_str(), "~" | "~~" | "~~*") || a.ty != Type::Name {
                    a = coerce_with_context(a, Type::Text, context)?;
                }
                b = coerce_with_context(b, Type::Text, context)?;
                if matches!(locale, Type::Collated(_)) {
                    b.ty = locale;
                }
            } else {
                if matches!(op.as_str(), "<<|" | "|>>" | "~=")
                    || (matches!(op.as_str(), "<->" | "<@" | "@>")
                        && (a.ty == super::geometry::spatial::POINT
                            || b.ty == super::geometry::spatial::POINT))
                {
                    return super::geometry::spatial::bind_op(op, a, b, expr.position);
                }
                if op == "||" && (a.ty.is_bits() || b.ty.is_bits()) {
                    return super::bits::bind(op, vec![a, b], expr.position, context);
                }
                let array = if a.ty == Type::Unknown { b.ty } else { a.ty };
                if matches!(op.as_str(), "@>" | "<@" | "&&")
                    && matches!(
                        array,
                        Type::Array(
                            super::array::Element::Scalar(super::discovery::Kind::Tid)
                                | super::array::Element::Text
                                | super::array::Element::Int4
                                | super::array::Element::Int8
                        )
                    )
                    && [a.ty, b.ty]
                        .iter()
                        .all(|t| *t == Type::Unknown || *t == array)
                {
                    a = coerce_with_context(a, array, context)?;
                    b = coerce_with_context(b, array, context)?;
                    for arg in [&mut a, &mut b] {
                        if let Kind::ArrayConstructor(_, items, false) = &arg.kind
                            && items.iter().all(|i| matches!(i.kind, Kind::Literal(..)))
                        {
                            arg.kind = Kind::Literal(evaluate(
                                arg,
                                &[],
                                &[],
                                EvaluationContext::default(),
                            )?);
                        }
                    }
                    return Ok(Bound {
                        ty: Type::Bool,
                        kind: Kind::Binary(op.clone(), Box::new(a), Box::new(b)),
                        label: "?column?".into(),
                    });
                }
                if op == "||" && matches!(a.ty, Type::Array(_)) && a.ty == b.ty {
                    return Ok(Bound {
                        ty: a.ty,
                        kind: Kind::Binary(op.clone(), Box::new(a), Box::new(b)),
                        label: "?column?".into(),
                    });
                }
                if op == "||" && text_concat_types(a.ty, b.ty) {
                    return text_concat(a, b);
                }
                if op == "||"
                    && matches!(
                        (a.ty, b.ty),
                        (Type::TsVector, Type::TsVector | Type::Unknown)
                            | (Type::Unknown, Type::TsVector)
                    )
                {
                    return Ok(Bound {
                        kind: Kind::Binary(
                            op.clone(),
                            Box::new(coerce(a, Type::TsVector)?),
                            Box::new(coerce(b, Type::TsVector)?),
                        ),
                        ty: Type::TsVector,
                        label: "?column?".into(),
                    });
                }
                if op == "||"
                    && !matches!(a.ty, Type::Hstore(_))
                    && !matches!(b.ty, Type::Hstore(_))
                {
                    return Err(SqlError::new("42883",format!("operator does not exist: {} || {}",a.ty.display_name(),b.ty.display_name())).at(expr.position).hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
                }
                if matches!(op.as_str(), "->" | "?" | "@>" | "<@" | "||") {
                    if !matches!(a.ty, Type::Hstore(_)) && !matches!(b.ty, Type::Hstore(_)) {
                        return Err(SqlError::new(
                            "42883",
                            "operator does not exist for these types",
                        )
                        .at(expr.position));
                    }
                    let (function, args) = match op.as_str() {
                        "->" => ("fetchval", vec![a, b]),
                        "?" => ("exist", vec![a, b]),
                        "@>" => ("hs_contains", vec![a, b]),
                        "<@" => ("hs_contains", vec![b, a]),
                        "||" => ("hs_concat", vec![a, b]),
                        _ => unreachable!(),
                    };
                    let mut bound = super::hstore_functions::bind(function, args, context)?;
                    bound.label = "?column?".into();
                    return Ok(bound);
                }
                if (matches!(a.ty, Type::Hstore(_)) || matches!(b.ty, Type::Hstore(_)))
                    && (!matches!(
                        op.as_str(),
                        "=" | "<>" | "!=" | "is distinct from" | "is not distinct from"
                    ) || context.search_path == super::SearchPath::Empty)
                {
                    return Err(SqlError::new(
                        "42883",
                        format!(
                            "operator does not exist: {} {op} {}",
                            a.ty.display_name(),
                            b.ty.display_name()
                        ),
                    )
                    .at(expr.position));
                }
                let circle = Type::Scalar(super::discovery::Kind::Circle);
                if a.ty == circle || b.ty == circle {
                    if let Some(function) = super::geometry::circle::operator(op) {
                        return super::geometry::bind(function, a, b, "?column?", expr.position);
                    }
                }
                if op == "<->" {
                    return Err(SqlError::new("0A000", "distance requires circle operands")
                        .at(expr.position));
                }
                let line = Type::Scalar(super::discovery::Kind::Line);
                if op == "=" && (a.ty == line || b.ty == line) {
                    return super::geometry::bind(
                        super::functions::Function::LineEq,
                        a,
                        b,
                        "?column?",
                        expr.position,
                    );
                }
                let op = match (composite, op.as_str()) {
                    (true, "=") => "is not distinct from",
                    (true, "!=" | "<>") => "is distinct from",
                    _ => op,
                };
                return comparison(op, a, b, expr.position, context);
            }
            (
                Kind::Binary(op.clone(), Box::new(a), Box::new(b)),
                Type::Bool,
                "?column?".into(),
            )
        }
        ExprKind::Array(args, target) => {
            let positions = args.iter().map(|arg| arg.position).collect::<Vec<_>>();
            let args = args.iter().map(child).collect::<Result<Vec<_>>>()?;
            return super::array_constructor::bind(
                args,
                &positions,
                *target,
                expr.position,
                context,
            );
        }
        ExprKind::ScalarArray(op, left, array, all) => {
            return super::scalar_array::bind(
                child(left)?,
                child(array)?,
                op,
                *all,
                expr.position,
                context,
            );
        }
        ExprKind::Exists(slot, keys) => {
            let types = context
                .membership_types
                .get(*slot)
                .filter(|types| types.len() == keys.len())
                .ok_or_else(|| SqlError::new("0A000", "EXISTS outside its SELECT"))?;
            let probes = keys
                .iter()
                .zip(types)
                .map(|(key, ty)| {
                    super::engine::membership::bind(child(key)?, *ty, context, key.position)
                })
                .collect::<Result<_>>()?;
            (Kind::Exists(*slot, probes), Type::Bool, "exists".into())
        }
        ExprKind::ArrayRows(local, args) => {
            return super::array_constructor::bind_rows(
                local.as_deref(),
                args,
                columns,
                context,
                |arg, scope| bind_depth(arg, scope, depth + 1, inaccessible, aliases, context),
            );
        }
        ExprKind::ArrayProbe(outer, slot) => {
            let Some([ty, key]) = context.membership_types.get(*slot).map(Vec::as_slice) else {
                return Err(SqlError::new("0A000", "ARRAY outside its SELECT"));
            };
            let array = child(outer)?;
            if !matches!(array.ty,Type::Array(element) if element.ty()==*key)
                || !matches!(
                    key,
                    Type::Oid
                        | Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Text
                        | Type::Name
                        | Type::Uuid
                )
            {
                return Err(SqlError::new(
                    "42883",
                    "ARRAY probe requires matching key and array element types",
                )
                .at(outer.position));
            }
            let element = super::array::Element::from_type(*ty)
                .ok_or_else(|| SqlError::new("0A000", "unsupported ARRAY subquery element"))?;
            (
                Kind::ArrayProbe(Box::new(array), *slot, element),
                Type::Array(element),
                "array".into(),
            )
        }
        ExprKind::ScalarSelect(slot) => {
            let types = context
                .membership_types
                .get(*slot)
                .ok_or_else(|| SqlError::new("0A000", "scalar subquery outside its scope"))?;
            let &[ty] = types.as_slice() else {
                return Err(
                    SqlError::new("42601", "subquery must return only one column")
                        .at(expr.position),
                );
            };
            (Kind::ScalarSelect(*slot), ty, "?column?".into())
        }
        ExprKind::InSelect(left, slot, negate) => {
            let needle = child(left)?;
            let types = context
                .membership_types
                .get(*slot)
                .ok_or_else(|| SqlError::new("0A000", "subquery outside its SELECT"))?;
            let needle = if let Kind::Row(fields) = needle.kind {
                if fields.len() != types.len() {
                    let message = if fields.len() > types.len() {
                        "subquery has too few columns"
                    } else {
                        "subquery has too many columns"
                    };
                    return Err(SqlError::new("42601", message).at(expr.position));
                }
                let fields = fields
                    .into_iter()
                    .zip(types)
                    .map(|(field, &ty)| {
                        super::engine::membership::bind(field, ty, context, expr.position)
                    })
                    .collect::<Result<Vec<_>>>()?;
                Bound {
                    kind: Kind::Row(fields),
                    ..needle
                }
            } else {
                let &[ty] = types.as_slice() else {
                    return Err(
                        SqlError::new("42601", "subquery has too many columns").at(expr.position)
                    );
                };
                super::engine::membership::bind(needle, ty, context, expr.position)?
            };
            (
                Kind::InSelect(Box::new(needle), *slot, *negate),
                Type::Bool,
                "?column?".into(),
            )
        }
        ExprKind::In(left, args, negate) => {
            let left_bound = child(left)?;
            let args = args
                .iter()
                .map(|arg| Ok((child(arg)?, arg.position, variable_position(arg).is_some())))
                .collect::<Result<Vec<_>>>()?;
            if matches!(left_bound.kind, Kind::Row(_)) {
                return super::record::membership(
                    left_bound,
                    args,
                    *negate,
                    expr.position,
                    context,
                );
            }
            return super::in_list::bind(
                left_bound,
                left.position,
                args,
                *negate,
                expr.position,
                context,
            );
        }
        ExprKind::Field(inner, name) => {
            let input = child(inner)?;
            if let Type::Composite(oid) = input.ty.domain_base() {
                let (i, (_, ty)) = context
                    .enums
                    .and_then(|e| e.base.composites.get(&oid))
                    .and_then(|f| f.iter().enumerate().find(|(_, c)| &c.0 == name))
                    .ok_or_else(|| {
                        SqlError::new("42703", format!("unknown composite field {name}"))
                    })?;
                return Ok(Bound {
                    ty: *ty,
                    kind: Kind::Field(Box::new(input), i + 1),
                    label: name.clone(),
                });
            }
            return super::record::bind_field(input, name, expr.position);
        }
        ExprKind::Row(_) => unreachable!("rows are bound before scalar dispatch"),
        ExprKind::AtZone(args) => {
            let mut values = args.iter().map(child).collect::<Result<Vec<_>>>()?;
            values.reverse();
            // Preserve the infix spelling in EXPLAIN, including unary AT LOCAL.
            use super::zone_call::Operation;
            let mut call = super::zone_call::bind("timezone", values, expr.position, context)?;
            if let Kind::Zone(op @ Operation::Timestamp, _) = &mut call.kind {
                *op = Operation::AtTimestamp;
            }
            return Ok(call);
        }
        ExprKind::Coalesce(args) => {
            let args_bound = args.iter().map(child).collect::<Result<Vec<_>>>()?;
            let positions: Vec<_> = args.iter().map(|arg| arg.position).collect();
            let (target, coerced) = common_type(args_bound, &positions, "COALESCE", context)?;
            (Kind::Coalesce(coerced), target, "coalesce".into())
        }
        ExprKind::Case(branches, fallback, test) => {
            let test = if let Some(test) = test {
                let bound = child(test)?;
                // Match PostgreSQL's type choice before resolving individual WHEN operators.
                Some(if bound.ty == Type::Unknown {
                    coerce_with_context(bound, Type::Text, context)?
                } else {
                    bound
                })
            } else {
                None
            };
            let mut conditions = Vec::new();
            let mut results = Vec::new();
            let mut positions = Vec::new();
            for (condition, result) in branches {
                conditions.push(super::case::condition(
                    test.as_ref(),
                    child(condition)?,
                    condition.position,
                    context,
                )?);
                results.push(child(result)?);
                positions.push(result.position);
            }
            let fallback_bound = child(fallback)?;
            let label = if preserves_label(fallback) {
                fallback_bound.label.clone()
            } else {
                "case".into()
            };
            return super::case::bind(
                conditions,
                results,
                positions,
                (fallback_bound, fallback.position),
                test,
                label,
                context,
            );
        }
        ExprKind::NullIf(args) => {
            let positions: Vec<_> = args.iter().map(|arg| arg.position).collect();
            return super::nullif::bind(
                args.iter().map(child).collect::<Result<_>>()?,
                &positions,
                expr.position,
                context,
            );
        }
        ExprKind::MinMax(greatest, args) => {
            let positions: Vec<_> = args.iter().map(|arg| arg.position).collect();
            return super::minmax::bind(
                *greatest,
                args.iter().map(child).collect::<Result<_>>()?,
                &positions,
                context,
            );
        }
        ExprKind::Call(name, args) if name == "\0option_array" => {
            let ty = Type::Array(super::array::Element::Text);
            let input = coerce(child(&args[0])?, ty)?;
            let inner = ["option_name", "option_value"].map(|name| Column {
                qualifier: Some("pg_options_to_table".to_owned()),
                name: name.into(),
                ty: Type::Text,
            });
            let project = bind_depth(&args[1], &inner, depth + 1, None, None, context)?;
            if !matches!(project.ty, Type::Text | Type::Unknown) {
                return Err(SqlError::new(
                    "0A000",
                    "foreign option arrays require a text projection",
                ));
            }
            (
                Kind::Binary(
                    name.clone(),
                    Box::new(input),
                    Box::new(coerce(project, Type::Text)?),
                ),
                ty,
                "array".into(),
            )
        }
        ExprKind::Call(name, args) if name == "pg_catalog.like_escape" => {
            return super::binary_string::bind(
                super::functions::Function::LikeEscape,
                "like_escape",
                args.iter().map(child).collect::<Result<_>>()?,
                context,
            );
        }
        ExprKind::Call(name, _) if name == "\0row_number" => {
            return Err(
                SqlError::new("42P20", "window function not allowed in this context")
                    .at(expr.position),
            );
        }
        ExprKind::Call(name, args) if name == "\0similar" => {
            return super::similar::bind(
                args.iter().map(child).collect::<Result<_>>()?,
                Type::Bool,
                context,
            );
        }
        ExprKind::Call(name, args) if name == "\0collate_c" => {
            let [arg] = args.as_slice() else {
                return Err(SqlError::new("42601", "invalid COLLATE expression"));
            };
            let input = child(arg)?;
            if !matches!(input.ty, Type::Text | Type::Varchar(_) | Type::Name) {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "collations are not supported by type {}",
                        input.ty.display_name()
                    ),
                )
                .at(expr.position));
            }
            return Ok(input);
        }
        ExprKind::Call(name, args)
            if args.len() == 1
                && matches!(
                    name.as_str(),
                    "\0prefix.?|"
                        | "\0prefix.?-"
                        | "\0prefix.@-@"
                        | "@-@"
                        | "isvertical"
                        | "ishorizontal"
                        | "lseg_length"
                        | "lseg_vertical"
                        | "lseg_horizontal"
                )
                && child(&args[0])?.ty == super::geometry::segment::LSEG =>
        {
            return Ok(super::geometry::segment::unary(name, child(&args[0])?));
        }
        ExprKind::Call(name, args)
            if args.len() == 1
                && matches!(name.as_str(), "diagonal" | "lseg")
                && child(&args[0])?.ty == super::geometry::segment::BOX =>
        {
            return Ok(super::geometry::segment::unary(name, child(&args[0])?));
        }
        ExprKind::Call(name, args) if name == "bound_box" && args.len() == 2 => {
            let ty = super::geometry::segment::BOX;
            return Ok(Bound {
                ty,
                label: name.clone(),
                kind: Kind::Binary(
                    name.clone(),
                    Box::new(coerce(child(&args[0])?, ty)?),
                    Box::new(coerce(child(&args[1])?, ty)?),
                ),
            });
        }
        ExprKind::Call(name, args) if name == "\0prefix.@-@" && args.len() == 1 => {
            let input = child(&args[0])?;
            if input.ty == super::geometry::path::PATH {
                return Ok(super::geometry::path::measure(
                    input,
                    super::geometry::Property::PathLength,
                    "?column?",
                ));
            }
            return super::operator::bind("@-@", vec![input], context);
        }
        ExprKind::Call(name, args) if name == "\0prefix.!!" => {
            return super::tsvector::edit::bind(
                "!!",
                args.iter().map(child).collect::<Result<_>>()?,
                expr.position,
            );
        }
        ExprKind::Call(name, args)
            if name.starts_with("\0prefix.") && context.search_path.public_visible(None) =>
        {
            return super::operator::bind(
                &name[8..],
                args.iter().map(child).collect::<Result<_>>()?,
                context,
            );
        }
        ExprKind::RoutineCall(name, args) => {
            let schema = name.schema.as_deref().unwrap_or("public");
            if let Some(op) = super::ranges::calls::Op::resolve(&name.name, Some(schema), context) {
                return op
                    .bind(
                        &name.name,
                        args.iter().map(child).collect::<Result<_>>()?,
                        context,
                    )
                    .map_err(|e| e.at(expr.position));
            }
            if let Some(r) = context.routines {
                return super::routines::bind_call(
                    &name.name,
                    r.named(schema, &name.name),
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                )
                .map_err(|e| {
                    if e.code == "42804" {
                        e
                    } else {
                        e.at(expr.position)
                    }
                });
            }
            return Err(SqlError::new(
                "42883",
                format!("function {} does not exist", name),
            ));
        }
        ExprKind::Call(name, _)
            if matches!(
                name.as_str(),
                "sum"
                    | "count"
                    | "min"
                    | "max"
                    | "bool_or"
                    | "bool_and"
                    | "every"
                    | "json_agg"
                    | "avg"
                    | "variance"
                    | "var_samp"
                    | "var_pop"
                    | "stddev"
                    | "stddev_samp"
                    | "stddev_pop"
            ) =>
        {
            return Err(SqlError::new(
                "42803",
                format!("aggregate {name} is not allowed in this context"),
            )
            .at(expr.position));
        }
        ExprKind::Call(name, args) => {
            if name == "timestamptz" && args.len() == 2 {
                let date = coerce_with_context(child(&args[0])?, Type::Date, context)?;
                let clock = child(&args[1])?;
                let timestamp = temporal::combine(date, clock, false, expr.position)?;
                let mut bound = coerce_with_context(timestamp, Type::Timestamptz(None), context)?;
                bound.label = name.clone();
                return Ok(bound);
            }
            if let Some(op) = super::xml_mapping::resolve(name) {
                return super::xml_mapping::bind(
                    name,
                    op,
                    args.iter().map(child).collect::<Result<_>>()?,
                );
            }

            if name == "multirange" && args.len() == 1 {
                let input = child(&args[0])?;
                let ty = input.ty.domain_base();
                if matches!(ty, Type::Range(_) | Type::Int4Range) {
                    let multi = super::ranges::multirange::union_type(ty, context.enums)
                        .ok_or_else(|| {
                            SqlError::new("0A000", "range has no registered multirange type")
                                .at(expr.position)
                        })?;
                    let arg = coerce_with_context(input, ty, context)?;
                    return super::ranges::calls::Op::Construct(multi).bind(
                        name,
                        vec![arg],
                        context,
                    );
                }
            }
            if let (Some(op), [a, b]) = (int4_operator(name), args.as_slice()) {
                let operand = |arg: &Expr| -> Result<Box<Bound>> {
                    let value = child(arg)?;
                    if !matches!(
                        value.ty.domain_base(),
                        Type::Int2 | Type::Int4 | Type::Unknown
                    ) {
                        return Err(SqlError::new(
                            "42883",
                            format!("function {name} is not supported for these argument types"),
                        )
                        .at(expr.position));
                    }
                    Ok(Box::new(coerce_with_context(value, Type::Int4, context)?))
                };
                return Ok(Bound {
                    kind: Kind::Binary(op.into(), operand(a)?, operand(b)?),
                    ty: Type::Int4,
                    label: name.clone(),
                });
            }
            if name == "int4multirange" {
                return super::int4range::multirange::constructor(
                    args.iter().map(child).collect::<Result<_>>()?,
                )
                .map_err(|e| e.at(expr.position));
            }
            if let Some(op) = super::ranges::calls::Op::resolve(name, None, context) {
                return op
                    .bind(
                        name,
                        args.iter().map(child).collect::<Result<_>>()?,
                        context,
                    )
                    .map_err(|e| e.at(expr.position));
            }
            if let ("\0array_slice", [input, start, end]) = (name.as_str(), args.as_slice()) {
                let array = child(input)?;
                return array_slice(
                    array,
                    [(child(start)?, start), (child(end)?, end)],
                    expr.position,
                );
            }
            if let ("starts_with", [text, prefix]) = (name.as_str(), args.as_slice()) {
                let as_text = |arg| {
                    let value = child(arg)?;
                    if value.ty != Type::Unknown
                        && value.ty.domain_base().string_cast_type() != Type::Text
                    {
                        return Err(SqlError::new(
                            "42883",
                            "starts_with requires two text arguments",
                        )
                        .at(expr.position));
                    }
                    coerce_with_context(value, Type::Text, context).map(Box::new)
                };
                return Ok(Bound {
                    kind: Kind::Binary(name.clone(), as_text(text)?, as_text(prefix)?),
                    ty: Type::Bool,
                    label: name.clone(),
                });
            }
            if let ("array_append", [array, item]) = (name.as_str(), args.as_slice()) {
                let array = child(array)?;
                let item = child(item)?;
                let missing = || {
                    SqlError::new(
                        "42883",
                        "array_append requires a compatible array and element",
                    )
                };
                let element = match array.ty {
                    Type::Array(e) => e,
                    Type::Unknown => super::array::Element::resolve(item.ty, context.enums)
                        .ok_or_else(missing)?,
                    _ => return Err(missing()),
                };
                let ty = Type::Array(element);
                let array = coerce_with_context(array, ty, context)?;
                let item = coerce_with_context(item, element.ty(), context)?;
                return Ok(Bound {
                    kind: Kind::Binary(name.clone(), Box::new(array), Box::new(item)),
                    ty,
                    label: name.clone(),
                });
            }
            if matches!(name.as_str(), "makeaclitem" | "array_fill") {
                return super::acl_functions::bind_call(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                );
            }
            if name == "width_bucket" {
                return super::width_bucket::bind_call(
                    args.iter().map(child).collect::<Result<_>>()?,
                )
                .map_err(|e| e.at(expr.position));
            }
            if let Some(op) = super::numeric::rounding::Op::named(name, args.len()) {
                return op
                    .bind(name, args.iter().map(child).collect::<Result<_>>()?)
                    .map_err(|e| e.at(expr.position));
            }
            if let Some(op) = super::float_math::named(name) {
                return super::float_math::bind_call(
                    name,
                    op,
                    args.iter().map(child).collect::<Result<_>>()?,
                );
            }
            if let Some(target) = super::hash_functions::target(name) {
                return super::hash_functions::bind_call(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    target,
                );
            }
            if matches!(
                name.as_str(),
                "text"
                    | "inet"
                    | "cidr"
                    | "host"
                    | "family"
                    | "abbrev"
                    | "broadcast"
                    | "network"
                    | "netmask"
                    | "hostmask"
                    | "set_masklen"
                    | "inet_same_family"
                    | "inet_merge"
            ) {
                return super::network::call(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    args.first().map_or(expr.position, |a| a.position),
                );
            }
            if matches!(
                name.as_str(),
                "satisfies_hash_partition" | "\0variadic.satisfies_hash_partition"
            ) {
                let variadic = name.starts_with('\0');
                if args.len() < 4 || (variadic && args.len() != 4) {
                    return Err(SqlError::new("42883", "invalid hash partition arguments"));
                }
                let values = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return Ok(Bound {
                    kind: Kind::HashPartition(values, variadic),
                    ty: Type::Bool,
                    label: "satisfies_hash_partition".into(),
                });
            }
            if name == "pg_my_temp_schema" && args.is_empty() {
                return Ok(Bound {
                    kind: Kind::TempNamespace,
                    ty: Type::Oid,
                    label: name.clone(),
                });
            }
            if name == "pg_backend_pid" && args.is_empty() {
                return Ok(Bound {
                    kind: Kind::BackendPid,
                    ty: Type::Int4,
                    label: name.clone(),
                });
            }
            if name == "date" && args.len() == 1 {
                let mut result =
                    coerce_mode_with_context(child(&args[0])?, Type::Date, true, context)?;
                result.label = name.clone();
                return Ok(result);
            }
            if matches!(name.as_str(), "current_database" | "current_catalog") && args.is_empty() {
                let db = context.database.ok_or_else(|| {
                    SqlError::new("0A000", "current_database needs a database context")
                })?;
                return Ok(Bound {
                    kind: Kind::Literal(Value::Text(db.into())),
                    ty: Type::Name,
                    label: name.clone(),
                });
            }
            if context.search_path == super::SearchPath::Public {
                let routine_name = name.strip_prefix("\0variadic.").unwrap_or(name);
                if let Some(r) = context
                    .routines
                    .filter(|r| r.named("public", routine_name).next().is_some())
                {
                    return super::routines::bind_call(
                        name,
                        r.named("public", routine_name),
                        args.iter().map(child).collect::<Result<_>>()?,
                        context,
                    )
                    .map_err(|e| {
                        if e.code == "42804" {
                            e
                        } else {
                            e.at(expr.position)
                        }
                    });
                }
            }
            let local = name.split_once('.').map_or(name.as_str(), |(_, n)| n);
            if name == "substring" && matches!(args.len(), 2 | 3) {
                let mut bound = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                let source = bound[0].ty.string_cast_type();
                if matches!(
                    source,
                    Type::Text | Type::Unknown | Type::Name | Type::Bytea
                ) {
                    if source != Type::Bytea
                        && bound.len() == 3
                        && bound[1..].iter().all(|a| {
                            matches!(
                                a.ty.string_cast_type(),
                                Type::Text | Type::Unknown | Type::Name
                            )
                        })
                    {
                        return super::similar::bind(bound, Type::Text, context);
                    }
                    if source != Type::Bytea
                        && bound.len() == 2
                        && !matches!(bound[1].ty, Type::Int2 | Type::Int4)
                    {
                        let pattern = coerce(bound.pop().unwrap(), Type::Text)?;
                        let input = coerce(bound.pop().unwrap(), Type::Text)?;
                        return Ok(Bound {
                            kind: Kind::Replace(vec![input, pattern]),
                            ty: Type::Text,
                            label: name.clone(),
                        });
                    }
                    return super::binary_string::bind(Function::Substr, name, bound, context);
                }
                return super::bits::bind(name, bound, expr.position, context);
            }
            if matches!(
                name.as_str(),
                "get_bit" | "set_bit" | "bit_count" | "overlay" | "substring"
            ) {
                let bound = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                if matches!(name.as_str(), "get_bit" | "set_bit" | "bit_count") {
                    return super::binary_string::bind_bit_overload(
                        name,
                        bound,
                        expr.position,
                        context,
                    );
                }
                if name == "overlay" && !bound.iter().take(2).any(|a| a.ty.is_bits()) {
                    return super::binary_string::bind(Function::Overlay, name, bound, context);
                }
                return super::bits::bind(name, bound, expr.position, context);
            }
            if let Some(f) = super::large_object::Operation::named(name) {
                return f.bind(
                    name,
                    args.iter().map(child).collect::<Result<Vec<_>>>()?,
                    context,
                );
            }
            if let Some(f) = super::txid::Function::named(name) {
                return f.bind(
                    name,
                    args.iter().map(child).collect::<Result<Vec<_>>>()?,
                    context,
                );
            }
            if let [left, right] = args.as_slice() {
                if let Some((op, l, r)) = super::geometry::lines::function(name) {
                    let a = child(left)?;
                    let b = child(right)?;
                    if [a.ty, b.ty].contains(&Type::Scalar(super::discovery::Kind::Line))
                        || !matches!(name.as_str(), "isparallel" | "isperp")
                    {
                        let a = coerce(a, l)?;
                        let b = coerce(b, r)?;
                        let ty = super::geometry::lines::result(op, l, r)
                            .expect("line function signature");
                        return super::geometry::lines::binary(op, a, b, ty, name);
                    }
                }
                let op = match name.as_str() {
                    "ishorizontal" => Some("?-"),
                    "isvertical" => Some("?|"),
                    "slope" => Some("slope"),
                    _ => None,
                };
                if let Some(op) = op {
                    let mut result = super::geometry::spatial::bind_op(
                        op,
                        child(left)?,
                        child(right)?,
                        expr.position,
                    )?;
                    result.label = name.clone();
                    return Ok(result);
                }
            }
            if matches!(
                name.as_str(),
                "#" | "npoints" | "poly_center" | "@@" | "point"
            ) && args.len() == 1
            {
                use super::discovery::Kind::{Circle, Path, Polygon};
                use super::geometry::Property;
                let input = child(&args[0])?;
                let property = match (name.as_str(), input.ty) {
                    ("#" | "npoints", Type::Scalar(Polygon | Path)) => Some(Property::PointCount),
                    ("poly_center" | "@@" | "point", Type::Scalar(Polygon)) => {
                        Some(Property::Center)
                    }
                    (
                        "@@" | "point",
                        Type::Scalar(super::discovery::Kind::Box | super::discovery::Kind::Lseg),
                    ) => Some(Property::Center),
                    ("@@" | "point", Type::Scalar(Circle)) => {
                        Some(Property::Circle(Function::Center))
                    }
                    _ => None,
                };
                if let Some(property) = property {
                    return Ok(Bound {
                        kind: Kind::GeometryProperty(property, Box::new(input)),
                        ty: if property == Property::PointCount {
                            Type::Int4
                        } else {
                            super::geometry::spatial::POINT
                        },
                        label: if matches!(name.as_str(), "#" | "@@") {
                            "?column?".into()
                        } else {
                            name.clone()
                        },
                    });
                }
            }
            if matches!(name.as_str(), "circle" | "polygon" | "box" | "path") {
                return super::geometry::polygon::constructor(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    expr.position,
                );
            }
            if let Some((ty, soft)) = super::reg_alias::lookup(name) {
                let [arg] = args.as_slice() else {
                    return Err(SqlError::new(
                        "42883",
                        format!("function {name} requires one argument"),
                    ));
                };
                let input = child(arg)?;
                if !matches!(
                    input.ty,
                    Type::Text | Type::Name | Type::Unknown | Type::Varchar(_)
                ) {
                    return Err(SqlError::new(
                        "42883",
                        format!(
                            "function {name}({}) does not exist",
                            input.ty.display_name()
                        ),
                    ));
                }
                return Ok(Bound {
                    kind: Kind::Registered(
                        Box::new(coerce(input, Type::Text)?),
                        soft,
                        arg.position,
                    ),
                    ty,
                    label: local.into(),
                });
            }
            if matches!(name.as_str(), "float8" | "int2" | "int4") && args.len() == 1 {
                let input = child(&args[0])?;
                if matches!(
                    input.ty.numeric_base(),
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Float4
                        | Type::Float8
                        | Type::Numeric
                        | Type::Unknown
                ) {
                    let ty = match name.as_str() {
                        "int2" => Type::Int2,
                        "int4" => Type::Int4,
                        _ => Type::Float8,
                    };
                    let mut result = coerce_mode(input, ty, true)?;
                    result.label = name.clone();
                    return Ok(result);
                }
            }
            if matches!(
                name.as_str(),
                "\0user" | "\0current_user" | "\0current_role"
            ) && args.is_empty()
            {
                return Ok(Bound {
                    label: name[1..].into(),
                    ty: Type::Name,
                    kind: Kind::Zone(super::zone_call::Operation::CurrentUser, vec![]),
                });
            }
            if name == "array_eq" && args.len() == 2 {
                return array_eq(args, expr.position, context, child);
            }
            if matches!(
                name.as_str(),
                "timezone"
                    | "current_schema"
                    | "current_setting"
                    | "to_timestamp"
                    | "make_date"
                    | "make_interval"
                    | "make_time"
                    | "date_trunc"
                    | "make_timestamp"
                    | "make_timestamptz"
                    | "date_bin"
                    | "date_add"
                    | "date_subtract"
            ) {
                return super::zone_call::bind(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    expr.position,
                    context,
                );
            }
            if let Some(
                function @ (Function::UuidV7
                | Function::UuidExtractVersion
                | Function::UuidExtractTimestamp),
            ) = named(name)
            {
                let (input, ty) = match function {
                    Function::UuidV7 => {
                        (Type::Scalar(super::discovery::Kind::Interval), Type::Uuid)
                    }
                    Function::UuidExtractVersion => (Type::Uuid, Type::Int2),
                    _ => (Type::Uuid, Type::Timestamptz(None)),
                };
                let wrong = || {
                    SqlError::new("42883", format!("unsupported function signature: {name}"))
                        .at(expr.position)
                };
                let args = match args.as_slice() {
                    [] if function == Function::UuidV7 => vec![],
                    [arg] => {
                        let value = child(arg)?;
                        if value.ty != input && value.ty != Type::Unknown {
                            return Err(wrong());
                        }
                        vec![coerce_with_context(value, input, context)?]
                    }
                    _ => return Err(wrong()),
                };
                return Ok(Bound {
                    kind: if args.is_empty() {
                        Kind::RandomUuid(function)
                    } else {
                        Kind::UuidFunction(function, args)
                    },
                    ty,
                    label: local.into(),
                });
            }
            if matches!(name.as_str(), "age" | "pg_catalog.age") && matches!(args.len(), 1 | 2) {
                let mut inputs = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                if inputs.iter().all(|arg| {
                    matches!(
                        arg.ty,
                        Type::Timestamp(_) | Type::Timestamptz(_) | Type::Date | Type::Unknown
                    )
                }) {
                    let target = if inputs
                        .iter()
                        .any(|arg| matches!(arg.ty, Type::Timestamp(_)))
                        && !inputs
                            .iter()
                            .any(|arg| matches!(arg.ty, Type::Timestamptz(_)))
                    {
                        Type::Timestamp(None)
                    } else {
                        Type::Timestamptz(None)
                    };
                    let timestamp = |arg: Bound| coerce_with_context(arg, target, context);
                    let right = timestamp(inputs.pop().expect("age argument"))?;
                    let left = if let Some(arg) = inputs.pop() {
                        timestamp(arg)?
                    } else {
                        // The one-argument overload uses midnight of CURRENT_DATE.
                        let now = Bound {
                            kind: Kind::TransactionTimestamp(None),
                            ty: Type::Timestamptz(None),
                            label: "current_timestamp".into(),
                        };
                        coerce_mode(coerce_mode(now, Type::Date, true)?, target, true)?
                    };
                    return Ok(Bound {
                        kind: Kind::TimestampAge(Box::new(left), Box::new(right)),
                        ty: Type::Scalar(super::discovery::Kind::Interval),
                        label: "age".into(),
                    });
                }
            }
            if args.len() == 1 {
                use super::clock_types::{INTERVAL, Justify};
                let justify = match name.as_str() {
                    "justify_hours" => Some(Justify::Hours),
                    "justify_days" => Some(Justify::Days),
                    "justify_interval" => Some(Justify::Interval),
                    _ => None,
                };
                if let Some(op) = justify {
                    let input = child(&args[0])?;
                    if matches!(input.ty.base_type(), Type::Unknown | INTERVAL) {
                        let input = coerce_with_context(input, INTERVAL, context)?;
                        return Ok(Bound {
                            kind: Kind::Justify(op, Box::new(input)),
                            ty: INTERVAL,
                            label: local.into(),
                        });
                    }
                }
            }
            if local == "isfinite" && args.len() == 1 {
                let input = child(&args[0])?;
                if matches!(
                    input.ty.base_type(),
                    Type::Date
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                        | super::clock_types::INTERVAL
                ) {
                    return Ok(Bound {
                        kind: Kind::IsFinite(Box::new(input)),
                        ty: Type::Bool,
                        label: "isfinite".into(),
                    });
                }
            }
            if matches!(name.as_str(), "date_part" | "extract") && args.len() == 2 {
                let unit = child(&args[0])?;
                let time = child(&args[1])?;
                if matches!(
                    time.ty.string_cast_type(),
                    Type::Date
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                        | Type::Scalar(
                            super::discovery::Kind::Time | super::discovery::Kind::Interval
                        )
                        | Type::Timetz(_)
                ) && matches!(
                    unit.ty,
                    Type::Text | Type::Unknown | Type::Varchar(_) | Type::Name
                ) {
                    let float = name == "date_part";
                    return Ok(Bound {
                        kind: Kind::TimePart(vec![coerce(unit, Type::Text)?, time], float),
                        ty: if float { Type::Float8 } else { Type::Numeric },
                        label: name.clone(),
                    });
                }
            }
            if super::vector_functions::named(local).is_some() {
                return super::vector_functions::bind(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                );
            }
            if local == "unaccent" {
                return super::unaccent_functions::bind(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                );
            }
            if super::extensions::TRIGRAM_FUNCTIONS.contains(&local) {
                return super::trigram_functions::bind(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                );
            }
            if super::extensions::HSTORE_FUNCTIONS.contains(&local) {
                return super::hstore_functions::bind(
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                );
            }

            if let Some(
                function @ (super::functions::Function::GenRandomUuid
                | super::functions::Function::UuidV4),
            ) = super::functions::named(name)
            {
                if !args.is_empty() {
                    return Err(
                        SqlError::new("42883", format!("{name} requires no arguments"))
                            .at(expr.position),
                    );
                }
                return Ok(Bound {
                    kind: Kind::RandomUuid(function),
                    ty: Type::Uuid,
                    label: super::functions::name_for_oid(function as u32)
                        .expect("registered UUID function")
                        .into(),
                });
            }
            if matches!(name.as_str(), "pi" | "pg_catalog.pi") {
                if !args.is_empty() {
                    return Err(
                        SqlError::new("42883", format!("{name} requires no arguments"))
                            .at(expr.position),
                    );
                }
                return Ok(Bound {
                    kind: Kind::Literal(Value::Float8(super::float8::Float8::new(
                        std::f64::consts::PI,
                    ))),
                    ty: Type::Float8,
                    label: "pi".into(),
                });
            }
            if let Some(f @ (Function::Random | Function::RandomNormal | Function::SetSeed)) =
                super::functions::named(name)
            {
                return super::random_call::bind(
                    f,
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    expr.position,
                    context,
                );
            }
            if matches!(
                name.as_str(),
                "clock_timestamp" | "pg_catalog.clock_timestamp"
            ) && args.is_empty()
            {
                return Ok(Bound {
                    kind: Kind::ClockTimestamp,
                    ty: Type::Timestamptz(None),
                    label: "clock_timestamp".into(),
                });
            }
            if super::functions::named(name) == Some(super::functions::Function::Now) {
                if !args.is_empty() {
                    return Err(
                        SqlError::new("42883", "now requires no arguments").at(expr.position)
                    );
                }
                return Ok(Bound {
                    kind: Kind::TransactionTimestamp(None),
                    ty: Type::Timestamptz(None),
                    label: "now".into(),
                });
            }
            if super::sequence::call::function(name).is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "sequence functions currently require one standalone SELECT call with literal arguments and no clauses",
                ));
            }
            use super::functions::{Function, named};
            if let Some(
                function @ (Function::UnicodeVersion
                | Function::UnicodeAssigned
                | Function::Normalize
                | Function::IsNormalized),
            ) = named(name)
            {
                let (arity, ty) = match function {
                    Function::UnicodeVersion => (0, Type::Text),
                    Function::UnicodeAssigned => (1, Type::Bool),
                    Function::Normalize => (2, Type::Text),
                    _ => (2, Type::Bool),
                };
                let invalid = || {
                    SqlError::new("42883", format!("invalid arguments for {name}"))
                        .at(expr.position)
                };
                if args.len() != arity {
                    return Err(invalid());
                }
                let mut values = Vec::with_capacity(arity);
                for arg in args {
                    let value = child(arg)?;
                    if !matches!(
                        value.ty.domain_base().string_cast_type(),
                        Type::Unknown
                            | Type::Text
                            | Type::Name
                            | Type::Char
                            | Type::Scalar(super::discovery::Kind::Bpchar)
                    ) {
                        return Err(invalid());
                    }
                    values.push(coerce_with_context(value, Type::Text, context)?);
                }
                return Ok(Bound {
                    kind: Kind::Unicode(function, values),
                    ty,
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::Version
                | Function::DatabaseEncoding
                | Function::NumaAvailable),
            ) = named(name)
            {
                if !args.is_empty() {
                    return Err(
                        SqlError::new("42883", format!("{name} requires no arguments"))
                            .at(expr.position),
                    );
                }
                let (value, ty) = match function {
                    Function::Version => (Value::Text(super::functions::version()), Type::Text),
                    // Squeal has no libnuma backend or mapped shared buffer pool.
                    Function::NumaAvailable => (Value::Bool(false), Type::Bool),
                    _ => (Value::Text("UTF8".into()), Type::Name),
                };
                return Ok(Bound {
                    kind: Kind::Literal(value),
                    ty,
                    label: name.clone(),
                });
            }
            if let Some(function @ (Function::TidOut | Function::TidSend | Function::Float4Send)) =
                named(name)
            {
                let [arg] = args.as_slice() else {
                    return Err(
                        SqlError::new("42883", "expected one output argument").at(expr.position)
                    );
                };
                let input = if function == Function::Float4Send {
                    coerce_with_context(child(arg)?, Type::Float4, context)?
                } else {
                    super::tid::argument(child(arg)?, expr.position)?
                };
                return Ok(Bound {
                    kind: Kind::ScalarOutput(function, Box::new(input)),
                    ty: if function != Function::TidOut {
                        Type::Bytea
                    } else {
                        Type::Cstring
                    },
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::Position
                | Function::StrPos
                | Function::ConvertFrom
                | Function::ConvertTo),
            ) = named(name)
            {
                let [a, b] = args.as_slice() else {
                    return Err(
                        SqlError::new("42883", format!("{name} requires two arguments"))
                            .at(expr.position),
                    );
                };
                return super::encoding::bind(
                    function,
                    child(a)?,
                    child(b)?,
                    expr.position,
                    context,
                );
            }
            if let Some(
                function @ (Function::MacTrunc
                | Function::MacSet7
                | Function::MacNot
                | Function::Mac8Not),
            ) = named(name)
            {
                let [arg] = args.as_slice() else {
                    return Err(SqlError::new("42883", "expected a MAC address").at(expr.position));
                };
                let input = child(arg)?;
                if function == Function::MacTrunc && input.ty.is_numeric() {
                    return super::numeric::rounding::Op::Trunc.bind(name, vec![input]);
                }
                if function == Function::MacTrunc && matches!(input.ty, Type::Float4 | Type::Float8)
                {
                    return super::float_math::bind_call(
                        name,
                        super::float_math::Op::Trunc,
                        vec![input],
                    );
                }
                return super::mac::bind_unary(Some(function), input, name, expr.position);
            }
            if matches!(
                named(name),
                Some(
                    Function::Publishable
                        | Function::PartitionRoot
                        | Function::PartitionKeyDef
                        | Function::PartitionConstraintDef
                )
            ) {
                let [arg] = args.as_slice() else {
                    return Err(
                        SqlError::new("42883", format!("{name} requires one argument"))
                            .at(expr.position),
                    );
                };
                if matches!(
                    named(name),
                    Some(Function::PartitionKeyDef | Function::PartitionConstraintDef)
                ) {
                    let oid = Box::new(coerce(child(arg)?, Type::Oid)?);
                    return Ok(Bound {
                        kind: if named(name) == Some(Function::PartitionKeyDef) {
                            Kind::PartitionKeyDef(oid)
                        } else {
                            Kind::PartitionConstraintDef(oid)
                        },
                        ty: Type::Text,
                        label: name.clone(),
                    });
                }
                let arg = coerce(child(arg)?, Type::Regclass)?;
                if named(name) == Some(Function::PartitionRoot) {
                    return Ok(Bound {
                        kind: Kind::PartitionRoot(Box::new(arg)),
                        ty: Type::Regclass,
                        label: name.clone(),
                    });
                }
                return Ok(Bound {
                    kind: Kind::Publishable(Box::new(arg)),
                    ty: Type::Bool,
                    label: name.clone(),
                });
            }
            if let Some(
                visible @ (Function::TableIsVisible
                | Function::TypeIsVisible
                | Function::RoutineIsVisible
                | Function::RoutineArguments
                | Function::RoutineResult
                | Function::RoutineDefinition),
            ) = named(name)
            {
                let invalid = || {
                    SqlError::new("42883", format!("{name} requires one oid argument"))
                        .at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                if !matches!(
                    input.ty.domain_base(),
                    Type::Unknown
                        | Type::Oid
                        | Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Regclass
                        | Type::Regproc
                        | Type::Regtype
                ) {
                    return Err(invalid());
                }
                if matches!(
                    visible,
                    Function::RoutineIsVisible
                        | Function::RoutineArguments
                        | Function::RoutineResult
                        | Function::RoutineDefinition
                ) {
                    return Ok(Bound {
                        kind: Kind::ColumnFunction(visible, vec![coerce(input, Type::Oid)?]),
                        ty: if visible != Function::RoutineIsVisible {
                            Type::Text
                        } else {
                            Type::Bool
                        },
                        label: name.clone(),
                    });
                }
                let input = Box::new(coerce(input, Type::Oid)?);
                return Ok(Bound {
                    kind: if visible == Function::TypeIsVisible {
                        Kind::TypeIsVisible(input)
                    } else {
                        Kind::TableIsVisible(input)
                    },
                    ty: Type::Bool,
                    label: name.clone(),
                });
            }
            if named(name) == Some(Function::CurrentSchemas) {
                let invalid = || {
                    SqlError::new("42883", "current_schemas requires one boolean argument")
                        .at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                if !matches!(input.ty, Type::Unknown | Type::Bool) {
                    return Err(invalid());
                }
                return Ok(Bound {
                    kind: Kind::CurrentSchemas(Box::new(coerce(input, Type::Bool)?)),
                    ty: Type::Array(super::array::Element::Name),
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::RowToJson
                | Function::ParseIdent
                | Function::ArrayDims
                | Function::Cardinality
                | Function::ArrayLower
                | Function::ArrayUpper
                | Function::ArrayLength
                | Function::AmValidate
                | Function::UserById
                | Function::ArrayToString
                | Function::DescribeObject
                | Function::Repeat
                | Function::Format
                | Function::Concat
                | Function::ConcatWs
                | Function::BothTrim
                | Function::LeftTrim
                | Function::RightTrim
                | Function::Reverse
                | Function::QuoteIdent
                | Function::QuoteLiteral
                | Function::TextRight
                | Function::ToDate
                | Function::ToNumber
                | Function::ToChar),
            ) = named(name.strip_prefix("\0variadic.").unwrap_or(name))
            {
                let values = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::identifiers::bind(
                    function,
                    name,
                    values,
                    expr.position,
                    args.last().map_or(expr.position, |a| a.position),
                );
            }
            if let Some(
                f @ (Function::Sha256
                | Function::ToBin
                | Function::ToOct
                | Function::ToHex
                | Function::Sha224
                | Function::Sha384
                | Function::Sha512
                | Function::Crc32
                | Function::Crc32c
                | Function::GetByte
                | Function::SetByte
                | Function::Decode
                | Function::Encode
                | Function::Chr
                | Function::Ascii
                | Function::Convert
                | Function::EncodingName
                | Function::UniStr
                | Function::Translate
                | Function::Lpad
                | Function::Rpad
                | Function::SplitPart
                | Function::RegexpMatch
                | Function::RegexpSplitToArray
                | Function::RegexpCount
                | Function::RegexpInstr
                | Function::LikeEscape
                | Function::RegexpLike
                | Function::RegexpSubstr
                | Function::Substr),
            ) = named(name)
            {
                return super::binary_string::bind(
                    f,
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    context,
                )
                .map_err(|err| {
                    if matches!(f, Function::ToBin | Function::ToOct | Function::ToHex) {
                        err.at(expr.position)
                    } else {
                        err
                    }
                });
            }
            if super::tsvector::edit::supported(name, args.len()) {
                let args = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::tsvector::edit::bind(name, args, expr.position);
            }
            if name == "json_build_object" {
                let fields = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                super::json::check_object(&fields)?;
                return Ok(Bound {
                    kind: Kind::JsonBuildObject(fields),
                    ty: Type::Json,
                    label: name.clone(),
                });
            }
            if named(name) == Some(Function::CurrTid) && args.len() == 2 {
                let relation = coerce(child(&args[0])?, Type::Text)?;
                let tid = super::tid::argument(child(&args[1])?, expr.position)?;
                return Ok(Bound {
                    kind: Kind::ColumnFunction(Function::CurrTid, vec![relation, tid]),
                    ty: super::tid::TYPE,
                    label: local.into(),
                });
            }
            if named(name) == Some(Function::StatisticsColumns) && args.len() == 1 {
                let id = coerce(child(&args[0])?, Type::Oid)?;
                return Ok(Bound {
                    ty: Type::Text,
                    label: name.clone(),
                    kind: Kind::ColumnFunction(Function::StatisticsColumns, vec![id]),
                });
            }
            if let Some(
                f @ (Function::IndexAmProperty
                | Function::IndexProperty
                | Function::IndexColumnProperty),
            ) = named(name)
            {
                return super::index_properties::bind(
                    f,
                    name,
                    args.iter().map(child).collect::<Result<_>>()?,
                    expr.position,
                );
            }
            if named(name) == Some(Function::PgGetExpr) {
                if let [a, b, pretty] = args.as_slice() {
                    return super::column_functions::bind(
                        Function::PgGetExpr,
                        child(a)?,
                        child(b)?,
                        Some(child(pretty)?),
                        name,
                        expr.position,
                    );
                }
            }
            if let Some(
                f @ (Function::PgGetTriggerdef
                | Function::PgGetConstraintdef
                | Function::PgGetIndexdef
                | Function::PgGetRuledef),
            ) = named(name)
            {
                let values = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::column_functions::catalog_definition(f, values, expr.position);
            }
            if let Some(
                function
                @ (Function::Replace | Function::RegexpReplace | Function::SchemaPrivilege),
            ) = named(name)
            {
                let arity = if function == Function::RegexpReplace {
                    4
                } else {
                    3
                };
                let invalid = || {
                    SqlError::new("42883", format!("{name} requires {arity} text arguments"))
                        .at(expr.position)
                };
                if args.len() != arity && !(arity == 4 && matches!(args.len(), 3 | 5 | 6)) {
                    return Err(invalid());
                }
                let mut values = Vec::with_capacity(arity);
                for (i, arg) in args.iter().enumerate() {
                    let value = child(arg)?;
                    if matches!(i, 3 | 4)
                        && (args.len() >= 5 || matches!(value.ty, Type::Int2 | Type::Int4))
                    {
                        if !matches!(value.ty, Type::Unknown | Type::Int2 | Type::Int4) {
                            return Err(invalid());
                        }
                        values.push(coerce(value, Type::Int4)?);
                        continue;
                    }
                    if !matches!(
                        value.ty.string_cast_type(),
                        Type::Unknown
                            | Type::Text
                            | Type::Name
                            | Type::Char
                            | Type::Scalar(super::discovery::Kind::Bpchar)
                    ) {
                        return Err(invalid());
                    }
                    values.push(coerce(value, Type::Text)?);
                }
                if values.len() < arity {
                    values.push(Bound {
                        kind: Kind::Literal(Value::Text(String::new())),
                        ty: Type::Text,
                        label: String::new(),
                    });
                }
                return Ok(Bound {
                    kind: if function == Function::SchemaPrivilege {
                        Kind::SchemaPrivilege(values)
                    } else {
                        Kind::Replace(values)
                    },
                    ty: if function == Function::SchemaPrivilege {
                        Type::Bool
                    } else {
                        Type::Text
                    },
                    label: name.clone(),
                });
            }
            if named(name) == Some(Function::Md5) {
                let invalid = || {
                    SqlError::new("42883", "md5 requires one text or bytea argument")
                        .at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                let target = match input.ty.domain_base().string_cast_type() {
                    Type::Bytea => Type::Bytea,
                    Type::Unknown
                    | Type::Text
                    | Type::Name
                    | Type::Char
                    | Type::Scalar(super::discovery::Kind::Bpchar) => Type::Text,
                    _ => return Err(invalid()),
                };
                return Ok(Bound {
                    kind: Kind::Md5(Box::new(coerce_with_context(input, target, context)?)),
                    ty: Type::Text,
                    label: name.clone(),
                });
            }
            if matches!(name.as_str(), "width" | "height") && args.len() == 1 {
                return super::geometry::box_property(name, child(&args[0])?, expr.position);
            }
            if let Some(
                function @ (Function::CircleArea
                | Function::Center
                | Function::CircleCenter
                | Function::Diameter
                | Function::Radius),
            ) = named(name)
            {
                let [arg] = args.as_slice() else {
                    return Err(SqlError::new(
                        "42883",
                        format!("{name} requires one circle argument"),
                    )
                    .at(expr.position));
                };
                let input = child(arg)?;
                if input.ty == super::geometry::path::PATH && function == Function::CircleArea {
                    return Ok(super::geometry::path::measure(
                        input,
                        super::geometry::Property::Area,
                        name,
                    ));
                }
                if input.ty == Type::Scalar(super::discovery::Kind::Box)
                    && matches!(function, Function::CircleArea | Function::Center)
                {
                    return super::geometry::box_property(name, input, expr.position);
                }
                return super::geometry::circle::bind_unary(function, input, name, arg.position);
            }
            if let Some(
                function @ (Function::IsOpen
                | Function::IsClosed
                | Function::POpen
                | Function::PClose),
            ) = named(name)
            {
                let invalid = || {
                    SqlError::new("42883", format!("{name} requires one path argument"))
                        .at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                let path = Type::Scalar(super::discovery::Kind::Path);
                if input.ty != Type::Unknown && input.ty != path {
                    return Err(invalid());
                }
                let input =
                    coerce_with_context(input, path, context).map_err(|e| e.at(arg.position))?;
                return Ok(Bound {
                    kind: Kind::PathFunction(function, Box::new(input)),
                    ty: if matches!(function, Function::IsOpen | Function::IsClosed) {
                        Type::Bool
                    } else {
                        path
                    },
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::CashWords | Function::CashLarger | Function::CashSmaller),
            ) = named(name)
            {
                let inputs = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::money::bind_function(function, name, inputs, expr.position, context);
            }
            if named(name) == Some(Function::ColumnCompression)
                && let [arg] = args.as_slice()
            {
                return Ok(Bound {
                    kind: Kind::Size(Function::ColumnCompression, vec![child(arg)?]),
                    ty: Type::Text,
                    label: name.clone(),
                });
            }
            if matches!(named(name), Some(Function::Gcd | Function::Lcm)) {
                let inputs = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::integer::bind_gcd_lcm(name, inputs, expr.position, context);
            }
            if let Some(
                function @ (Function::SizePretty
                | Function::SizeBytes
                | Function::RelationSize
                | Function::RelationFilenode
                | Function::FilenodeRelation),
            ) = named(name)
            {
                let inputs = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::dbsize::bind(function, name, inputs, expr.position, context);
            }
            if named(name) == Some(Function::Floor) && args.len() == 1 {
                return floor(child(&args[0])?, expr.position);
            }
            if named(name) == Some(Function::Abs) {
                let invalid =
                    || SqlError::new("42883", "abs requires a numeric argument").at(expr.position);
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let mut input = child(arg)?;
                if input.ty == Type::Unknown {
                    input = coerce_with_context(input, Type::Float8, context)?;
                }
                let ty = input.ty.numeric_base();
                if !matches!(
                    ty,
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Float4
                        | Type::Float8
                        | Type::Numeric
                ) {
                    return Err(invalid());
                }
                return Ok(Bound {
                    kind: Kind::Abs(Box::new(input)),
                    ty,
                    label: name.clone(),
                });
            }
            if named(name) == Some(Function::Masklen) {
                let invalid = || {
                    SqlError::new("42883", "masklen requires an inet argument").at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                if input.ty == super::network::CIDR {
                    return Ok(Bound {
                        kind: Kind::Masklen(Box::new(super::network::as_inet(input)?)),
                        ty: Type::Int4,
                        label: name.clone(),
                    });
                }
                if !matches!(input.ty, Type::Unknown | Type::Inet) {
                    return Err(invalid());
                }
                return Ok(Bound {
                    kind: Kind::Masklen(Box::new(coerce_with_context(input, Type::Inet, context)?)),
                    ty: Type::Int4,
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::Length
                | Function::CharLength
                | Function::BitLength
                | Function::OctetLength
                | Function::Lower
                | Function::Upper
                | Function::Initcap
                | Function::Casefold),
            ) = named(name)
            {
                let invalid = || {
                    SqlError::new("42883", format!("{name} requires a text argument"))
                        .at(expr.position)
                };
                let [arg] = args.as_slice() else {
                    return Err(invalid());
                };
                let input = child(arg)?;
                if matches!(
                    input.ty.domain_base(),
                    Type::Range(_) | Type::Int4Range | Type::MultiRange(_) | Type::Int4MultiRange
                ) && matches!(function, Function::Lower | Function::Upper)
                {
                    use super::ranges::calls::Op;
                    let op = if function == Function::Lower {
                        Op::Lower
                    } else {
                        Op::Upper
                    };
                    return op.bind(name, vec![input], context);
                }
                if function == Function::Length && input.ty == super::geometry::path::PATH {
                    return Ok(super::geometry::path::measure(
                        input,
                        super::geometry::Property::PathLength,
                        name,
                    ));
                }
                if name == "length" && input.ty == super::geometry::segment::LSEG {
                    return Ok(super::geometry::segment::unary(name, input));
                }
                if matches!(function, Function::Length | Function::BitLength) && input.ty.is_bits()
                {
                    return super::bits::bind(name, vec![input], expr.position, context);
                }
                let unit = match function {
                    Function::BitLength => LengthUnit::Bits,
                    Function::OctetLength => LengthUnit::Bytes,
                    Function::Length if input.ty == Type::Bytea => LengthUnit::Bytes,
                    _ => LengthUnit::Characters,
                };
                if input.ty == Type::Bytea && unit != LengthUnit::Characters {
                    return Ok(Bound {
                        kind: Kind::CharLength(Box::new(input), unit),
                        ty: Type::Int4,
                        label: name.clone(),
                    });
                }
                if !matches!(
                    input.ty.string_cast_type(),
                    Type::Unknown
                        | Type::Text
                        | Type::Name
                        | Type::Char
                        | Type::Scalar(super::discovery::Kind::Bpchar)
                ) {
                    return Err(SqlError::new("42883",format!("function {name}({}) does not exist",input.ty.display_name())).at(expr.position).hint("No function matches the given name and argument types. You might need to add explicit type casts."));
                }
                let ty = input.ty;
                let input = Box::new(if matches!(ty, Type::Collated(_)) {
                    input
                } else {
                    coerce(input, Type::Text)?
                });
                use super::collation::Transform;
                let output = if matches!(ty, Type::Collated(_)) {
                    ty
                } else {
                    Type::Text
                };
                let (kind, ty) = match function {
                    Function::Lower => (Kind::CaseMap(Transform::Lower, input), output),
                    Function::Initcap => (Kind::CaseMap(Transform::Title, input), output),
                    Function::Casefold => (Kind::CaseMap(Transform::Fold, input), output),
                    Function::Upper => (Kind::CaseMap(Transform::Upper, input), output),
                    _ => (Kind::CharLength(input, unit), Type::Int4),
                };
                return Ok(Bound {
                    kind,
                    ty,
                    label: name.clone(),
                });
            }
            if let Some(
                function @ (Function::EnumFirst | Function::EnumLast | Function::EnumRange),
            ) = named(name)
            {
                let inputs = args.iter().map(child).collect::<Result<Vec<_>>>()?;
                return super::enum_functions::bind(name, function, inputs, expr.position, context);
            }
            if named(name) == Some(Function::EnumIn) {
                if args.len() != 2 {
                    return Err(SqlError::new("42883", "enum_in requires cstring, oid"));
                }
                let mut values = Vec::new();
                for (arg, target) in args.iter().zip([Type::Cstring, Type::Oid]) {
                    let bound = child(arg)?;
                    if bound.ty != Type::Unknown
                        && bound.ty != target
                        && !(target == Type::Oid
                            && matches!(bound.ty, Type::Int2 | Type::Int4 | Type::Int8))
                    {
                        return Err(SqlError::new("42883", "enum_in requires cstring, oid"));
                    }
                    values.push(coerce_with_context(bound, target, context)?);
                }
                return Ok(Bound {
                    kind: Kind::EnumInput(values),
                    ty: Type::AnyEnum,
                    label: name.clone(),
                });
            }
            if matches!(
                named(name),
                Some(
                    Function::NumericIn
                        | Function::DomainIn
                        | Function::TimeIn
                        | Function::TimetzIn
                        | Function::IntervalIn
                        | Function::BpcharIn
                        | Function::BitIn
                        | Function::VarbitIn
                        | Function::VarcharIn
                        | Function::TimestampIn
                        | Function::TimestamptzIn
                        | Function::ArrayIn
                        | Function::RangeIn
                        | Function::AnyRangeIn
                )
            ) {
                let numeric = named(name) == Some(Function::NumericIn);
                let timestamptz = named(name) == Some(Function::TimestamptzIn);
                let timestamp = named(name) == Some(Function::TimestampIn) || timestamptz;
                let array = named(name) == Some(Function::ArrayIn);
                let range = matches!(named(name), Some(Function::RangeIn | Function::AnyRangeIn));
                if args.len() != 3 {
                    return Err(SqlError::new(
                        "42883",
                        format!("{name} requires cstring, oid, integer"),
                    ));
                }
                let targets = [Type::Cstring, Type::Oid, Type::Int4];
                let mut values = Vec::new();
                for (arg, target) in args.iter().zip(targets) {
                    let bound = child(arg)?;
                    if bound.ty != Type::Unknown
                        && bound.ty != target
                        && !(target == Type::Oid
                            && matches!(bound.ty, Type::Int2 | Type::Int4 | Type::Int8))
                        && !(target == Type::Int4 && bound.ty == Type::Int2)
                    {
                        return Err(SqlError::new(
                            "42883",
                            format!("{name} requires cstring, oid, integer"),
                        ));
                    }
                    values.push(coerce(bound, target)?);
                }
                return Ok(Bound {
                    kind: if range {
                        Kind::RangeInput(values, named(name) == Some(Function::AnyRangeIn))
                    } else if numeric {
                        Kind::NumericInput(values)
                    } else if array {
                        Kind::ArrayInput(values)
                    } else if timestamp || named(name) == Some(Function::TimetzIn) {
                        Kind::TimestampInput(values)
                    } else {
                        Kind::StringInput(values)
                    },
                    ty: if named(name) == Some(Function::DomainIn) {
                        Type::Any
                    } else if let Some(ty @ Type::Scalar(_)) =
                        named(name).and_then(Function::input_type)
                    {
                        ty
                    } else if named(name) == Some(Function::BitIn) {
                        Type::Bit(None)
                    } else if named(name) == Some(Function::VarbitIn) {
                        Type::Varbit(None)
                    } else if range {
                        Type::AnyRange
                    } else if numeric {
                        Type::Numeric
                    } else if array {
                        Type::AnyArray
                    } else if named(name) == Some(Function::TimetzIn) {
                        Type::Timetz(None)
                    } else if timestamptz {
                        Type::Timestamptz(None)
                    } else if timestamp {
                        Type::Timestamp(None)
                    } else {
                        Type::Varchar(None)
                    },
                    label: name.clone(),
                });
            }
            if let Some(target) = named(name).and_then(Function::input_type) {
                if args.len() != 1 {
                    return Err(SqlError::new(
                        "42883",
                        format!("unsupported function signature: {name}"),
                    ));
                }
                let input = child(&args[0])?;
                if !matches!(input.ty, Type::Unknown | Type::Cstring) {
                    return Err(SqlError::new(
                        "42883",
                        format!("function {name} requires a cstring argument"),
                    ));
                }
                return Ok(Bound {
                    kind: Kind::Input(target, Box::new(coerce(input, Type::Cstring)?)),
                    ty: target,
                    label: name.clone(),
                });
            }
            if let [arg] = args.as_slice()
                && named(name).is_none()
                && !name.starts_with('\0')
            {
                // Registered public candidates have already been tried. A
                // temporary type is not a function search path candidate.
                return super::routines::bind_call(
                    name,
                    std::iter::empty(),
                    vec![child(arg)?],
                    context,
                )
                .map_err(|error| error.at(expr.position));
            }
            if args.len() != 2 {
                return Err(SqlError::new(
                    "42883",
                    format!("unsupported function signature: {name}"),
                ));
            }
            let a = child(&args[0])?;
            let b = child(&args[1])?;
            let kind = match named(name) {
                Some(
                    function @ (Function::TidEq
                    | Function::TidNe
                    | Function::TidGt
                    | Function::TidLt
                    | Function::TidGe
                    | Function::TidLe
                    | Function::BtTidCmp
                    | Function::TidLarger
                    | Function::TidSmaller),
                ) => return super::tid::pair(function, a, b, expr.position),
                Some(
                    function @ (Function::Point
                    | Function::Line
                    | Function::Lseg
                    | Function::LineEq
                    | Function::CircleDistance
                    | Function::CircleEq
                    | Function::CircleNe
                    | Function::CircleLt
                    | Function::CircleGt
                    | Function::CircleLe
                    | Function::CircleGe),
                ) => {
                    return super::geometry::bind(function, a, b, name, expr.position);
                }
                Some(
                    function @ (Function::TsLexize
                    | Function::ToTsQuery
                    | Function::PhraseToTsQuery
                    | Function::ToTsVector
                    | Function::SetWeight),
                ) => {
                    return super::tsvector::search::bind(function, a, b, expr.position);
                }
                Some(function @ (Function::BoolEq | Function::BoolNe)) => Kind::Binary(
                    if function == Function::BoolEq {
                        "="
                    } else {
                        "<>"
                    }
                    .into(),
                    Box::new(boolean_expr(a)?),
                    Box::new(boolean_expr(b)?),
                ),
                Some(
                    function @ (Function::FormatType
                    | Function::ShobjDescription
                    | Function::ObjDescription
                    | Function::ColDescription
                    | Function::PgGetExpr),
                ) => {
                    return super::column_functions::bind(
                        function,
                        a,
                        b,
                        None,
                        name,
                        expr.position,
                    );
                }
                Some(Function::ArrayPosition) => {
                    return super::array_position::bind(a, b, expr.position, context);
                }
                Some(Function::TextLeft) => {
                    if !matches!(
                        a.ty.string_cast_type(),
                        Type::Unknown
                            | Type::Text
                            | Type::Name
                            | Type::Char
                            | Type::Scalar(super::discovery::Kind::Bpchar)
                    ) || !matches!(b.ty, Type::Unknown | Type::Int2 | Type::Int4)
                    {
                        return Err(SqlError::new(
                            "42883",
                            "left requires text and integer arguments",
                        )
                        .at(expr.position));
                    }
                    return Ok(Bound {
                        kind: Kind::TextLeft(
                            Box::new(coerce(a, Type::Text)?),
                            Box::new(coerce(b, Type::Int4)?),
                        ),
                        ty: Type::Text,
                        label: name.clone(),
                    });
                }
                Some(Function::InputIsValid) => {
                    if ![Type::Text, Type::Name, Type::Char, Type::Unknown]
                        .contains(&a.ty.string_cast_type())
                        || ![Type::Text, Type::Name, Type::Char, Type::Unknown]
                            .contains(&b.ty.string_cast_type())
                    {
                        return Err(SqlError::new(
                            "42883",
                            "pg_input_is_valid requires text arguments",
                        ));
                    }
                    Kind::Valid(
                        Box::new(coerce(a, Type::Text)?),
                        Box::new(coerce(b, Type::Text)?),
                    )
                }
                _ => {
                    return Err(SqlError::new(
                        "42883",
                        format!("function {name} is not supported"),
                    ));
                }
            };
            (kind, Type::Bool, name.clone())
        }
    };
    Ok(Bound { kind, ty, label })
}

pub fn evaluate(
    expr: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    context.check_timeout()?;
    // Nested expressions also consume stack between SQL calls.
    let mut context = context;
    if context.sql_calls.is_some() {
        if context.sql_depth >= 9 {
            return Err(SqlError::new("54001", "stack depth limit exceeded"));
        }
        context.sql_depth += 1;
    }
    // Recursive SQL calls should not retain the scalar operator dispatch frame.
    if let Kind::SqlCall(call, args) = &expr.kind {
        let values = args
            .iter()
            .map(|arg| evaluate(arg, row, parameters, context))
            .collect::<Result<Vec<_>>>()?;
        return call.invoke(&values, context);
    }
    if let Kind::Row(fields) = &expr.kind {
        return super::record::evaluate(fields, row, parameters, context);
    }
    evaluate_scalar(expr, row, parameters, context)
}

fn evaluate_scalar(
    expr: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let result = match &expr.kind {
        Kind::Random => {
            super::random_call::evaluate(super::functions::Function::Random, &[], context)?
        }
        Kind::ClockTimestamp => Value::Timestamptz(super::clock::MessageTime::now()?.micros()),
        Kind::RandomUuid(f @ super::functions::Function::UuidV7) => {
            super::uuid::evaluate(*f, None, context)?
        }
        Kind::RandomUuid(_) => Value::Uuid(super::uuid::random()?),
        Kind::UuidFunction(f, args) => super::uuid::evaluate(
            *f,
            args.first()
                .map(|a| evaluate(a, row, parameters, context))
                .transpose()?,
            context,
        )?,
        Kind::TransactionTimestamp(precision) => {
            let value = context.transaction_timestamp.ok_or_else(|| {
                SqlError::new(
                    "XX000",
                    "transaction timestamp missing from execution context",
                )
            })?;
            Value::Timestamptz(super::timestamptz::round(value, *precision)?)
        }
        Kind::Nextval(_) => {
            return Err(SqlError::new(
                "0A000",
                "sequence defaults require session execution",
            ));
        }
        Kind::InferredParameter(_) => {
            return Err(SqlError::new(
                "XX000",
                "unresolved parameter inference in execution",
            ));
        }
        Kind::Literal(value) => value.clone(),
        Kind::Lag(input) => evaluate(input, row, parameters, context)?,
        Kind::TempNamespace => Value::Integer(context.temp_namespace.into()),
        Kind::BackendPid => Value::Integer(context.backend_pid.into()),
        Kind::RowNumber => Value::Integer(
            context
                .row_number
                .ok_or_else(|| SqlError::new("XX000", "missing row number"))?,
        ),
        Kind::Exists(slot, probes) => {
            let keys = probes
                .iter()
                .map(|p| evaluate(p, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing EXISTS scope"))?
                .exists(*slot, &keys, row, parameters, context)?
        }
        Kind::CorrelatedScalar(slot, probes, filter) => {
            let values = probes
                .iter()
                .map(|p| evaluate(p, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing scalar subquery scope"))?
                .correlated(*slot, filter, &values, parameters, context)?
        }
        Kind::ScalarSelect(slot) => context
            .memberships
            .ok_or_else(|| SqlError::new("XX000", "missing subquery scope"))?
            .scalar(*slot, row, parameters, context)?,
        Kind::Field(inner, index) => match evaluate(inner, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Record(record) => record
                .field(*index)
                .filter(|(ty, _)| *ty == expr.ty)
                .ok_or_else(|| SqlError::new("XX000", "record field descriptor mismatch"))?
                .1
                .clone(),
            _ => return Err(SqlError::new("XX000", "expected record value")),
        },
        Kind::RowCompare(op, pairs) => super::record::compare(op, pairs, row, parameters, context)?,
        Kind::Row(_) => unreachable!("rows are evaluated before scalar dispatch"),
        Kind::JsonBuildObject(fields) => super::json::object(fields, row, parameters, context)?,
        Kind::GroupedSelect(key, slot) => {
            let key = evaluate(key, row, parameters, context)?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing subquery scope"))?
                .grouped(*slot, key, parameters, context)?
        }
        Kind::ArrayProbe(outer, slot, element) => {
            let probe = evaluate(outer, row, parameters, context)?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing subquery scope"))?
                .probe(*slot, probe, *element, parameters, context)?
        }
        Kind::ArraySelect(key, slot, element) => {
            let key = evaluate(key, row, parameters, context)?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing subquery scope"))?
                .array(*slot, key, *element, parameters, context)?
        }
        Kind::InSelect(needle, slot, negate) => {
            let value = evaluate(needle, row, parameters, context)?;
            context
                .memberships
                .ok_or_else(|| SqlError::new("XX000", "missing subquery scope"))?
                .test(*slot, value, *negate, parameters, context)?
        }
        Kind::In(plan) => super::in_list::evaluate(plan, row, parameters, context)?,
        Kind::ScalarArray(plan) => super::scalar_array::evaluate(plan, row, parameters, context)?,
        Kind::ArrayRows(element, args) => {
            super::array_constructor::evaluate_rows(*element, args, row, parameters, context)?
        }
        Kind::ArrayConstructor(element, args, nested) => {
            super::array_constructor::evaluate(*element, args, *nested, row, parameters, context)?
        }
        Kind::Parameter(index) => parameters.get(*index).cloned().ok_or_else(|| {
            SqlError::new("42P02", format!("there is no parameter ${}", index + 1))
        })?,
        Kind::Column(index) => row[*index].clone(),
        Kind::Registered(inner, soft, pos) => super::reg_alias::resolve(
            evaluate(inner, row, parameters, context)?,
            expr.ty,
            *soft,
            context,
        )
        .map_err(|e| e.at(*pos))?,
        Kind::LargeObject(function, args) => function.evaluate(
            &args
                .iter()
                .map(|e| evaluate(e, row, parameters, context))
                .collect::<Result<Vec<_>>>()?,
            context,
        )?,
        Kind::Txid(function, args) => function.evaluate(
            expr.ty,
            &args
                .iter()
                .map(|e| evaluate(e, row, parameters, context))
                .collect::<Result<Vec<_>>>()?,
            context,
        )?,
        Kind::Perform(inner, handler) => {
            let (raise, code, notice) = handler.as_ref();
            match evaluate(inner, row, parameters, context) {
                Ok(_) => return Err(SqlError::new("P0001", raise)),
                Err(e) if e.code == code => context
                    .txid
                    .ok_or_else(|| SqlError::new("0A000", "routine notices require a session"))?
                    .notice(notice)?,
                Err(e) => return Err(e),
            }
            Value::Text(String::new())
        }
        Kind::Cast(inner, explicit) => cast_context(
            evaluate(inner, row, parameters, context)?,
            inner.ty,
            expr.ty,
            *explicit,
            context,
        )?,
        Kind::Size(function, args) => super::dbsize::evaluate(
            *function,
            evaluate(&args[0], row, parameters, context)?,
            args.get(1)
                .map(|fork| evaluate(fork, row, parameters, context))
                .transpose()?,
            context,
        )?,
        Kind::Justify(op, inner) => op.apply(evaluate(inner, row, parameters, context)?)?,
        Kind::IsFinite(inner) => match evaluate(inner, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Date(day) => Value::Bool(!matches!(day, i32::MIN | i32::MAX)),
            Value::Timestamp(t) | Value::Timestamptz(t) => {
                Value::Bool(!matches!(t, i64::MIN | i64::MAX))
            }
            Value::Scalar(super::discovery::Kind::Interval, text) => {
                Value::Bool(!text.ends_with("infinity"))
            }
            _ => unreachable!("bound finite input"),
        },
        Kind::Floor(inner) => match evaluate(inner, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Float8(x) => Value::Float8(super::float8::Float8::new(x.get().floor())),
            _ => unreachable!("bound floor input"),
        },
        Kind::Abs(inner) => match evaluate(inner, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(value) => {
                let magnitude = value
                    .checked_abs()
                    .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?;
                cast(Value::Integer(magnitude), Type::Int8, expr.ty)?
            }
            Value::Float4(value) => Value::Float4(super::float4::Float4::new(value.get().abs())),
            Value::Float8(value) => Value::Float8(super::float8::Float8::new(value.get().abs())),
            Value::Numeric(value) => Value::Numeric(value.abs()),
            _ => return Err(SqlError::new("XX000", "invalid abs argument")),
        },
        Kind::UnaryPlus(inner) => evaluate(inner, row, parameters, context)?,
        Kind::UnaryMinus(inner) => match evaluate(inner, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(value) => {
                let negated = value.checked_neg().ok_or_else(|| {
                    SqlError::new("22003", format!("{} out of range", expr.ty.display_name()))
                })?;
                cast(Value::Integer(negated), Type::Int8, expr.ty)?
            }
            Value::Float4(value) => Value::Float4(super::float4::Float4::new(-value.get())),
            Value::Float8(value) => Value::Float8(super::float8::Float8::new(-value.get())),
            Value::Numeric(value) => Value::Numeric(value.negate()),
            Value::Scalar(super::discovery::Kind::Interval, text) => {
                super::clock_types::negate(&text)?
            }
            _ => return Err(SqlError::new("XX000", "invalid unary minus operand")),
        },
        Kind::NullIf(left, right) => {
            super::nullif::evaluate(left, right, row, parameters, context)?
        }
        Kind::MinMax(greatest, args) => {
            super::minmax::evaluate(*greatest, args, row, parameters, context)?
        }
        Kind::Case(branches, fallback, test) => super::case::evaluate(
            test.as_deref(),
            branches,
            fallback,
            row,
            parameters,
            context,
        )?,
        Kind::Coalesce(args) => {
            let mut value = Value::Null;
            for arg in args {
                value = evaluate(arg, row, parameters, context)?;
                if value != Value::Null {
                    break;
                }
            }
            value
        }
        Kind::Not(inner) => match evaluate(inner, row, parameters, context)? {
            Value::Bool(v) => Value::Bool(!v),
            _ => Value::Null,
        },
        Kind::Is(inner, target, negate) => {
            let value = evaluate(inner, row, parameters, context)?;
            if let (None, Value::Record(record)) = (target, &value) {
                return Ok(Value::Bool(record.null_test(*negate)));
            }
            Value::Bool(
                (match target {
                    Some(v) => value == Value::Bool(*v),
                    None => value == Value::Null,
                }) != *negate,
            )
        }
        Kind::Binary(op, a, b) => {
            if op == "overlaps" {
                return temporal::overlaps(a, b, row, parameters, context);
            }
            let types = (a.ty, b.ty);
            let a = evaluate(a, row, parameters, context)?;
            match op.as_str() {
                _ if super::geometry::path::accepts(op, types.0, types.1) => {
                    super::geometry::path::evaluate(op, a, evaluate(b, row, parameters, context)?)?
                }
                _ if super::geometry::lines::result(op, types.0, types.1).is_some() => {
                    super::geometry::lines::evaluate(op, a, evaluate(b, row, parameters, context)?)?
                }
                _ if super::geometry::segment::signature(op, types.0, types.1).is_some() => {
                    super::geometry::segment::evaluate(
                        op,
                        a,
                        evaluate(b, row, parameters, context)?,
                    )?
                }
                _ if super::geometry::circle::candidate(op, types.0)
                    && [types.0, types.1]
                        .contains(&Type::Scalar(super::discovery::Kind::Circle)) =>
                {
                    super::geometry::circle::spatial(op, a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-" | "*" | "/" | "<>" | "!=" | "?-" | "?|" | "##" | "slope"
                    if types.0 == super::geometry::spatial::POINT =>
                {
                    super::geometry::spatial::evaluate(
                        op,
                        a,
                        evaluate(b, row, parameters, context)?,
                    )?
                }
                "+" | "-" if types.0 == Type::Date && temporal::clock(types.1) => {
                    temporal::combine_values(a, evaluate(b, row, parameters, context)?, op == "-")?
                }
                "+" | "-" if expr.ty == Type::Date => {
                    let right = evaluate(b, row, parameters, context)?;
                    match (a, right) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Date(day), Value::Integer(n))
                        | (Value::Integer(n), Value::Date(day)) => Value::Date(
                            super::date::shift_days(day, if op == "-" { -n } else { n })?,
                        ),
                        _ => unreachable!("bound date and day count"),
                    }
                }
                "-" if types == (Type::Date, Type::Date) => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Date(left), Value::Date(right)) => {
                            if [left, right]
                                .iter()
                                .any(|d| matches!(*d, i32::MIN | i32::MAX))
                            {
                                return Err(SqlError::new(
                                    "22008",
                                    "cannot subtract infinite dates",
                                ));
                            }
                            Value::Integer(i64::from(left) - i64::from(right))
                        }
                        _ => unreachable!("bound dates"),
                    }
                }
                "array_append" => {
                    let Type::Array(element) = types.0 else {
                        unreachable!("bound array_append")
                    };
                    super::array::append(a, evaluate(b, row, parameters, context)?, element)?
                }
                "@>" | "<@" | "&&" if matches!(types.0, Type::Array(_)) => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Array(left), Value::Array(right)) => {
                            let (all, subset) = if op == "@>" {
                                (left, right)
                            } else {
                                (right, left)
                            };
                            let keys = all.values.iter().collect::<std::collections::BTreeSet<_>>();
                            let present = |v: &Value| *v != Value::Null && keys.contains(v);
                            Value::Bool(if op == "&&" {
                                subset.values.iter().any(present)
                            } else {
                                subset.values.iter().all(present)
                            })
                        }
                        _ => {
                            return Err(SqlError::new(
                                "XX000",
                                "invalid array containment operands",
                            ));
                        }
                    }
                }
                "\0option_array" => {
                    super::array::options(a, |pair| evaluate(b, pair, parameters, context))?
                }
                "unnest_prefix" => super::array::prefix(a, evaluate(b, row, parameters, context)?)?,
                "path_inter" => {
                    super::geometry::path_inter(a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-" | "&" | "|" | "<<" | ">>" | "&&" | ">>="
                    if types.0 == Type::Inet || types.1 == Type::Inet =>
                {
                    super::network::binary(op, a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-" | "*" | "/"
                    if types.0 == super::money::TYPE || types.1 == super::money::TYPE =>
                {
                    super::money::binary(op, a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-" if types.0.is_numeric() && types.1.is_numeric() => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Numeric(a), Value::Numeric(b)) => {
                            Value::Numeric(a.combine(b, op == "-")?)
                        }
                        _ => return Err(SqlError::new("XX000", "invalid numeric operands")),
                    }
                }
                "+" | "-" | "/" if matches!(expr.ty, Type::Float4 | Type::Float8) => {
                    super::product::float_arithmetic(op, a, evaluate(b, row, parameters, context)?)?
                }
                "=" | "<" | ">" | "<=" | ">="
                    if types.0 == Type::Scalar(super::discovery::Kind::Box) =>
                {
                    super::geometry::box_compare(op, a, evaluate(b, row, parameters, context)?)?
                }
                "circle" | "polygon" | "box" | "path" | "single_box" => {
                    super::geometry::polygon::construct(
                        op,
                        a,
                        evaluate(b, row, parameters, context)?,
                    )?
                }
                "<<" | ">>" | "&<" | "&>" | "&<|" | "|&>" | "&&" | "~=" | "<<|" | "|>>" | "<@"
                | "@>" | "<->"
                    if super::geometry::polygon::region(types.0) =>
                {
                    super::geometry::polygon::evaluate(
                        op,
                        a,
                        evaluate(b, row, parameters, context)?,
                    )?
                }
                "[]" | "<<" | ">>" | "<<|" | "|>>" | "~=" | "<->" | "<@" | "@>"
                    if (op == "[]" && types.0 == super::geometry::spatial::BOX)
                        || types.0 == super::geometry::spatial::POINT
                        || types.1 == super::geometry::spatial::POINT =>
                {
                    super::geometry::spatial::evaluate(
                        op,
                        a,
                        evaluate(b, row, parameters, context)?,
                    )?
                }
                "#" | "&" | "|" if matches!(expr.ty, Type::Int2 | Type::Int4 | Type::Int8) => {
                    super::integer::binary(op, a, evaluate(b, row, parameters, context)?, expr.ty)?
                }
                "&" | "|" if types.0.is_mac() => {
                    super::mac::binary(op, a, evaluate(b, row, parameters, context)?)?
                }
                "@@" | "|" => super::tsvector::matching::evaluate(
                    op,
                    a,
                    evaluate(b, row, parameters, context)?,
                )?,
                "[]" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Text(text), Value::Integer(index)) if types.0 == Type::AclArray => {
                        let array = super::array::input(
                            &text,
                            super::array::Element::Text,
                            false,
                            context,
                        )?;
                        usize::try_from(index)
                            .ok()
                            .and_then(|i| i.checked_sub(1))
                            .and_then(|i| array.values.get(i))
                            .cloned()
                            .unwrap_or(Value::Null)
                    }
                    (Value::Array(array), Value::Integer(index)) => {
                        match array.dimensions.as_slice() {
                            [dim] => array
                                .values
                                .get((index - i64::from(dim.lower)) as usize)
                                .cloned()
                                .unwrap_or(Value::Null),
                            _ => Value::Null,
                        }
                    }
                    (Value::Scalar(kind, text), Value::Integer(index))
                        if super::discovery::vector_element(Type::Scalar(kind)).is_some() =>
                    {
                        super::discovery::vector_at(&text, index)?
                    }
                    _ => return Err(SqlError::new("XX000", "invalid array subscript")),
                },
                "||" if matches!(expr.ty, Type::Array(_)) => {
                    super::array::concat(a, evaluate(b, row, parameters, context)?)?
                }
                "||" if expr.ty == Type::Text => {
                    super::identifiers::concat(a, evaluate(b, row, parameters, context)?)?
                }
                "||" => super::tsvector::search::concat(a, evaluate(b, row, parameters, context)?)?,
                "-" | "*" | "<<" | ">>" | "gcd" | "lcm"
                    if matches!(expr.ty, Type::Int2 | Type::Int4 | Type::Int8) =>
                {
                    super::integer::binary(op, a, evaluate(b, row, parameters, context)?, expr.ty)?
                }
                "+" | "-" if types.0 == Type::PgLsn || types.1 == Type::PgLsn => {
                    super::lsn::binary(op, a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-" | "*" | "/"
                    if expr.ty == super::clock_types::INTERVAL
                        && (types.0 == expr.ty || types.1 == expr.ty) =>
                {
                    super::clock_types::binary(op, a, evaluate(b, row, parameters, context)?)?
                }
                "+" | "-"
                    if types.0 == super::clock_types::INTERVAL
                        || types.1 == super::clock_types::INTERVAL =>
                {
                    super::clock_types::apply_interval(
                        a,
                        evaluate(b, row, parameters, context)?,
                        op == "-",
                        context.timezone,
                    )?
                }
                "+" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Integer(a), Value::Integer(b)) => {
                        let sum = a
                            .checked_add(b)
                            .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?;
                        cast_context(Value::Integer(sum), Type::Int8, expr.ty, true, context)?
                    }
                    _ => return Err(SqlError::new("XX000", "invalid addition operands")),
                },
                "*" => super::product::evaluate(a, evaluate(b, row, parameters, context)?)?,
                "^" if expr.ty == Type::Numeric => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Numeric(x), Value::Numeric(y)) => Value::Numeric(x.power(&y)?),
                        _ => return Err(SqlError::new("XX000", "invalid numeric power operands")),
                    }
                }
                "^" if expr.ty == Type::Float8 => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Float8(x), Value::Float8(y)) => Value::Float8(x.power(y)?),
                        _ => return Err(SqlError::new("XX000", "invalid float8 operands")),
                    }
                }
                "-" => super::clock_types::subtract(
                    a,
                    evaluate(b, row, parameters, context)?,
                    context,
                )?,
                "/" | "%" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Integer(_), Value::Integer(0)) => {
                        return Err(SqlError::new("22012", "division by zero"));
                    }
                    (Value::Integer(n), Value::Integer(divisor)) if op == "%" => {
                        // MIN % -1 is zero even though the quotient is unrepresentable.
                        Value::Integer(if divisor == -1 { 0 } else { n % divisor })
                    }
                    (Value::Integer(n), Value::Integer(divisor)) => {
                        let quotient = n
                            .checked_div(divisor)
                            .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?;
                        cast_context(Value::Integer(quotient), Type::Int8, expr.ty, true, context)?
                    }
                    (Value::Numeric(n), Value::Numeric(divisor)) => {
                        use super::numeric::Division;
                        let mode = if op == "%" {
                            Division::Remainder
                        } else {
                            Division::Decimal
                        };
                        Value::Numeric(n.divide(&divisor, mode)?)
                    }
                    _ => return Err(SqlError::new("XX000", "invalid division operands")),
                },
                "<<=" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Inet(ip), Value::Inet(network)) => {
                        Value::Bool(ip.contained_by(network))
                    }
                    _ => return Err(SqlError::new("XX000", "invalid inet operands")),
                },
                "~" | "!~" | "~*" | "!~*" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Text(text), Value::Text(pattern)) => Value::Bool(
                        super::collation::locale(b.ty).matches(
                            &text,
                            &pattern,
                            op.ends_with('*'),
                        )? != op.starts_with('!'),
                    ),
                    _ => {
                        return Err(SqlError::new(
                            "XX000",
                            "invalid regular expression operands",
                        ));
                    }
                },
                "~~" | "~~*" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Bytes(text), Value::Bytes(pattern)) if op == "~~" => {
                        Value::Bool(super::text_like::matches_bytes(&text, &pattern)?)
                    }
                    (
                        Value::Text(mut text)
                        | Value::Scalar(super::discovery::Kind::Bpchar, mut text),
                        Value::Text(mut pattern),
                    ) => {
                        // PostgreSQL's C locale folds only ASCII letters.
                        if op == "~~*" {
                            text.make_ascii_lowercase();
                            pattern.make_ascii_lowercase();
                        }
                        Value::Bool(super::text_like::matches(&text, &pattern)?)
                    }
                    _ => return Err(SqlError::new("XX000", "invalid LIKE operands")),
                },
                "->" | "->>" => match (a, evaluate(b, row, parameters, context)?) {
                    (Value::Null, _) | (_, Value::Null) => Value::Null,
                    (Value::Json(document), key) => {
                        super::json::extract(&document, &key, op == "->>")?
                    }
                    (Value::Jsonb(document), key) => {
                        super::jsonb::extract(&document, &key, op == "->>")
                    }
                    _ => return Err(SqlError::new("XX000", "invalid JSON field extraction")),
                },
                "bttidcmp" | "tidlarger" | "tidsmaller" => {
                    let b = evaluate(b, row, parameters, context)?;
                    if a == Value::Null || b == Value::Null {
                        Value::Null
                    } else if op == "bttidcmp" {
                        Value::Integer(a.cmp(&b) as i64)
                    } else if op == "tidlarger" {
                        a.max(b)
                    } else {
                        a.min(b)
                    }
                }
                "and" if a == Value::Bool(false) => Value::Bool(false),
                "~<~" | "~>~" | "~<=~" | "~>=~" | "^@" | "starts_with" => {
                    match (a, evaluate(b, row, parameters, context)?) {
                        (Value::Null, _) | (_, Value::Null) => Value::Null,
                        (Value::Text(a), Value::Text(b)) => Value::Bool(match op.as_str() {
                            "^@" | "starts_with" => a.starts_with(&b),
                            "~<~" => a < b,
                            "~>~" => a > b,
                            "~<=~" => a <= b,
                            _ => a >= b,
                        }),
                        _ => {
                            return Err(SqlError::new("42804", "pattern comparison requires text"));
                        }
                    }
                }
                "or" if a == Value::Bool(true) => Value::Bool(true),
                "and" | "or" => {
                    let b = evaluate(b, row, parameters, context)?;
                    let decisive = Value::Bool(op == "or");
                    if b == decisive {
                        decisive
                    } else if a == Value::Null || b == Value::Null {
                        Value::Null
                    } else {
                        Value::Bool(op == "and")
                    }
                }
                _ => {
                    let b = evaluate(b, row, parameters, context)?;
                    if op == "=" {
                        if let Some(result) =
                            super::routines::domain_equality(&a, types.0, &b, types.1, context)?
                        {
                            return Ok(result);
                        }
                    }
                    if let Some(ordering) = compare_values(&a, types.0, &b, types.1, context)? {
                        Value::Bool(match op.as_str() {
                            "=" | "is not distinct from" => ordering.is_eq(),
                            "<>" | "!=" | "is distinct from" => !ordering.is_eq(),
                            "<" => ordering.is_lt(),
                            ">" => ordering.is_gt(),
                            "<=" => !ordering.is_gt(),
                            ">=" => !ordering.is_lt(),
                            _ => unreachable!(),
                        })
                    } else {
                        match op.as_str() {
                            "is distinct from" => Value::Bool(a != b),
                            "is not distinct from" => Value::Bool(a == b),
                            _ => Value::Null,
                        }
                    }
                }
            }
        }
        Kind::Input(target, input) => {
            let value = evaluate(input, row, parameters, context)?;
            // These are actual type input calls, not SQL casts from cstring.
            cast_context(value, Type::Unknown, *target, false, context)?
        }
        Kind::HstoreCall(op, oid, function_oid, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::hstore_functions::evaluate(*op, *oid, *function_oid, &values, context)?
        }
        Kind::SqlCall(..) => unreachable!("SQL calls handled before scalar evaluation"),
        Kind::UnaccentCall(extension, function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::unaccent_functions::evaluate(*extension, *function, &values, context)?
        }
        Kind::TrigramCall(op, extension, function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::trigram_functions::evaluate(*op, *extension, *function, &values, context)?
        }
        Kind::EnumFunction(function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::enum_functions::evaluate(*function, expr.ty, &values, context)?
        }
        Kind::EnumInput(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if let [Value::Text(label), Value::Integer(oid)] = values.as_slice() {
                Value::Enum(super::enums::input_with_path(
                    label,
                    *oid as u32,
                    context
                        .enums
                        .unwrap_or_else(|| super::enums::empty_registry()),
                    context.search_path,
                )?)
            } else {
                return Err(SqlError::new("XX000", "invalid enum input arguments"));
            }
        }
        Kind::MultiRange(op, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            op.evaluate(&values)?
        }
        Kind::NumericCall(op, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            op.evaluate(values)?
        }
        Kind::RangeCall(op, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            op.evaluate(&values, expr.ty)?
        }
        Kind::RangeInput(args, pseudo) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if *pseudo {
                return Err(SqlError::new(
                    "0A000",
                    "cannot accept a value of type anyrange",
                ));
            } else if let [Value::Text(text), Value::Integer(oid), Value::Integer(_)] =
                values.as_slice()
            {
                if let Some(kind) = super::ranges::KINDS
                    .into_iter()
                    .find(|kind| i64::from(kind.oid()) == *oid)
                    .or_else(|| context.enums?.range(u32::try_from(*oid).ok()?))
                {
                    return kind.input(text, context);
                }
                if *oid != 3904 {
                    return Err(SqlError::new(
                        "0A000",
                        format!("range type OID {oid} is not supported"),
                    ));
                }
                Value::Int4Range(super::int4range::input(text)?)
            } else {
                return Err(SqlError::new("XX000", "invalid range input arguments"));
            }
        }
        Kind::ArraySlice(args) => {
            let mut array = evaluate(&args[0], row, parameters, context)?;
            let start = evaluate(&args[1], row, parameters, context)?;
            let end = evaluate(&args[2], row, parameters, context)?;
            if array == Value::Null || start == Value::Null || end == Value::Null {
                return Ok(Value::Null);
            }
            let (Value::Array(a), Value::Integer(lo), Value::Integer(hi)) =
                (&mut array, start, end)
            else {
                return Err(SqlError::new("XX000", "invalid array slice"));
            };
            match a.dimensions.as_mut_slice() {
                [] => (),
                [dim] => {
                    let lower = i64::from(dim.lower);
                    let start = (lo - lower).clamp(0, dim.length as i64) as usize;
                    let end = (hi - lower + 1).clamp(start as i64, dim.length as i64) as usize;
                    a.values.truncate(end);
                    a.values.drain(..start);
                    dim.lower = 1;
                    dim.length = end - start;
                    if start == end {
                        a.dimensions.clear()
                    }
                }
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "multidimensional array slices are unsupported",
                    ));
                }
            }
            array
        }
        Kind::ArrayInput(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if let [
                Value::Text(text),
                Value::Integer(oid),
                Value::Integer(typmod),
            ] = values.as_slice()
            {
                use super::array::Element;
                let element = match Element::from_element_oid(*oid) {
                    Some(Element::Varchar(_)) => {
                        Element::Varchar((*typmod >= 4).then_some((*typmod - 4) as u32))
                    }
                    Some(Element::Timestamp | Element::Timestamptz | Element::Numeric)
                        if *typmod >= 0 =>
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "array element modifier is not supported",
                        ));
                    }
                    Some(element) => element,
                    None => {
                        return Err(SqlError::new(
                            "0A000",
                            format!("array element type OID {oid} is not supported"),
                        ));
                    }
                };
                Value::Array(Box::new(super::array::input(
                    text, element, false, context,
                )?))
            } else {
                return Err(SqlError::new("XX000", "invalid array input arguments"));
            }
        }
        Kind::BitString(function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::bits::evaluate(*function, &values)?
        }
        Kind::BinaryString(function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::binary_string::evaluate(*function, &values)?
        }
        Kind::HashPartition(args, variadic) => {
            let values = args
                .iter()
                .map(|a| evaluate(a, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::engine::hash_partition::satisfies(args, &values, *variadic, context)?
        }
        Kind::Identifier(function, args, variadic) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::identifiers::evaluate(
                *function,
                &values,
                args.first().map(|a| a.ty),
                *variadic,
                context,
            )?
        }
        Kind::WidthBucket(args) => super::width_bucket::evaluate(args, row, parameters, context)?,
        Kind::FloatMath(op, args) => {
            super::float_math::evaluate(*op, args, row, parameters, context)?
        }
        Kind::AclCall(fill, args) => {
            super::acl_functions::evaluate(*fill, args, row, parameters, context)?
        }
        Kind::HashValue(trim, args) => {
            super::hash_functions::evaluate(*trim, args, row, parameters, context)?
        }
        Kind::XmlMapping(op, args) => {
            super::xml_mapping::execute(*op, args, row, parameters, context)?
        }
        Kind::Network(op, args) => super::network::eval(
            op,
            &args
                .iter()
                .map(|a| evaluate(a, row, parameters, context))
                .collect::<Result<Vec<_>>>()?,
        )?,
        Kind::Zone(op, args) => super::zone_call::evaluate(*op, args, row, parameters, context)?,
        Kind::TimestampAge(a, b) => super::clock_types::age(
            evaluate(a, row, parameters, context)?,
            evaluate(b, row, parameters, context)?,
            context.timezone,
        )?,
        Kind::TimePart(args, float) => super::clock_types::time_part(
            evaluate(&args[0], row, parameters, context)?,
            evaluate(&args[1], row, parameters, context)?,
            *float,
            context.timezone,
        )?,
        Kind::Search(function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::tsvector::edit::evaluate(*function, values)?
        }
        Kind::Unicode(function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::unicode::evaluate(*function, &values)?
        }
        Kind::SchemaPrivilege(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                return Ok(Value::Null);
            }
            let [
                Value::Text(role),
                Value::Text(name),
                Value::Text(privileges),
            ] = values.as_slice()
            else {
                unreachable!()
            };
            if role != "public" {
                return Err(SqlError::new(
                    "0A000",
                    "only PUBLIC privileges are supported",
                ));
            }
            let grants = context
                .relations
                .ok_or_else(|| SqlError::new("0A000", "schema privileges require a catalog"))?;
            let bits = grants.schema_grants.get(name).ok_or_else(|| {
                SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
            })?;
            let mut requested = 0;
            for privilege in privileges.split(',') {
                requested |= match privilege.trim().to_ascii_lowercase().as_str() {
                    "usage" => 1,
                    "create" => 2,
                    "usage with grant option" | "create with grant option" => 0,
                    _ => {
                        return Err(SqlError::new(
                            "22023",
                            format!("unrecognized privilege type: \"{}\"", privilege.trim()),
                        ));
                    }
                };
            }
            Value::Bool(bits & requested != 0)
        }
        Kind::Similar(args) => {
            let values = args
                .iter()
                .map(|a| evaluate(a, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::similar::evaluate(expr.ty, &values)?
        }
        Kind::Replace(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if let [
                Value::RawText(b),
                Value::Text(pattern),
                Value::Text(to),
                Value::Text(flags),
            ] = values.as_slice()
            {
                if !flags.is_empty() {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported regex flags for malformed text",
                    ));
                }
                super::text_search_fields::replace_raw(b, pattern, to)?
            } else if let [Value::Text(text), Value::Text(pattern)] = values.as_slice() {
                super::text_search_fields::substring(text, pattern)?
                    .map_or(Value::Null, Value::Text)
            } else if let [Value::Text(text), Value::Text(from), Value::Text(to)] =
                values.as_slice()
            {
                Value::Text(super::text_search_fields::replace(text.clone(), from, to)?)
            } else if let [
                Value::Text(text),
                Value::Text(pattern),
                Value::Text(to),
                options @ ..,
            ] = values.as_slice()
            {
                let (start, n, flags) = match options {
                    [Value::Text(flags)] => (1, None, flags.as_str()),
                    [Value::Integer(start)] => (*start, None, ""),
                    [Value::Integer(start), Value::Integer(n)] => (*start, Some(*n), ""),
                    [Value::Integer(start), Value::Integer(n), Value::Text(flags)] => {
                        (*start, Some(*n), flags.as_str())
                    }
                    _ => return Err(SqlError::new("XX000", "invalid regexp_replace options")),
                };
                Value::Text(super::text_search_fields::regexp_replace(
                    text, pattern, to, flags, start, n,
                )?)
            } else {
                return Err(SqlError::new("XX000", "invalid replace arguments"));
            }
        }
        Kind::StringInput(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if expr.ty == Type::Any {
                super::domains::input(&values, context)?
            } else if values.contains(&Value::Null) {
                Value::Null
            } else if let [Value::Text(text), Value::Integer(_), Value::Integer(typmod)] =
                values.as_slice()
            {
                if let Type::Scalar(kind) = expr.ty {
                    kind.parse_with_context(text, *typmod as i32, context)?
                } else if expr.ty.is_bits() {
                    let width = (*typmod > 0).then_some(*typmod as u32);
                    let ty = if matches!(expr.ty, Type::Bit(_)) {
                        Type::Bit(width)
                    } else {
                        Type::Varbit(width)
                    };
                    super::bits::input(text, ty, false)?
                } else {
                    Value::Text(super::varchar::input(
                        text.clone(),
                        (*typmod >= 4).then_some((*typmod - 4) as u32),
                        false,
                    )?)
                }
            } else {
                return Err(SqlError::new("XX000", "invalid string input arguments"));
            }
        }
        Kind::VectorInput(kind, oid, function, args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::vector_functions::evaluate(*kind, *oid, *function, &values, context)?
        }
        Kind::Cash(function, args) => {
            let values = args
                .iter()
                .map(|a| evaluate(a, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::money::function(*function, &values)?
        }
        Kind::NumericInput(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if let [Value::Text(text), Value::Integer(_), Value::Integer(typmod)] =
                values.as_slice()
            {
                let target = super::numeric::packed_modifier(
                    i32::try_from(*typmod)
                        .map_err(|_| SqlError::new("22003", "integer out of range"))?,
                )?;
                Value::Numeric(super::numeric::input(text)?.apply(target)?)
            } else {
                return Err(SqlError::new("XX000", "invalid numeric input arguments"));
            }
        }
        Kind::TimestampInput(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            if values.contains(&Value::Null) {
                Value::Null
            } else if let [Value::Text(text), Value::Integer(_), Value::Integer(typmod)] =
                values.as_slice()
            {
                if matches!(expr.ty, Type::Timetz(_)) {
                    if !(-1..=6).contains(typmod) {
                        return Err(SqlError::new(
                            "22023",
                            "time precision must be between 0 and 6",
                        ));
                    }
                    return Ok(Value::Timetz(super::timetz::input(
                        text,
                        (*typmod >= 0).then_some(*typmod as u8),
                        context,
                    )?));
                }
                let timestamptz = matches!(expr.ty, Type::Timestamptz(_));
                let value = if timestamptz {
                    super::timestamptz::input_with_context(text, context)?
                } else {
                    super::timestamp::input_with_context(text, context)?
                };
                if value == i64::MIN || value == i64::MAX {
                    if timestamptz {
                        Value::Timestamptz(value)
                    } else {
                        Value::Timestamp(value)
                    }
                } else {
                    if !(-1..=6).contains(typmod) {
                        return Err(SqlError::new(
                            "22023",
                            format!("timestamp({typmod}) precision must be between 0 and 6"),
                        ));
                    }
                    let precision = (*typmod >= 0).then_some(*typmod as u8);
                    if timestamptz {
                        Value::Timestamptz(super::timestamptz::round(value, precision)?)
                    } else {
                        Value::Timestamp(super::timestamp::round(value, precision)?)
                    }
                }
            } else {
                return Err(SqlError::new("XX000", "invalid timestamp input arguments"));
            }
        }
        Kind::PartitionConstraintDef(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(oid) => context
                .relations
                .and_then(|r| r.partition_constraints.get(oid as u32))
                .map_or(Value::Null, Value::Text),
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "invalid partition constraint argument",
                ));
            }
        },
        Kind::PartitionKeyDef(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(oid) => context
                .relations
                .and_then(|r| r.partition_keys.get(&(oid as u32)))
                .cloned()
                .map_or(Value::Null, Value::Text),
            _ => return Err(SqlError::new("XX000", "invalid partition key argument")),
        },
        Kind::PartitionRoot(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Relation(id) => context
                .relations
                .and_then(|r| r.partition_roots.get(&id))
                .copied()
                .map_or(Value::Null, Value::Relation),
            _ => return Err(SqlError::new("XX000", "invalid partition argument")),
        },
        Kind::Publishable(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Relation(oid) => super::regclass::publishable(oid, context),
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "invalid publishable relation argument",
                ));
            }
        },
        Kind::TypeIsVisible(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(oid) => super::regtype::visible(oid as u32, context),
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "invalid pg_type_is_visible argument",
                ));
            }
        },
        Kind::TableIsVisible(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(oid) => super::regclass::visible(oid as u32, context),
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "invalid pg_table_is_visible argument",
                ));
            }
        },
        Kind::CurrentSchemas(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Bool(implicit) => super::functions::current_schemas(context, implicit),
            _ => return Err(SqlError::new("XX000", "invalid current_schemas argument")),
        },
        Kind::ExtractEpoch(input) => {
            super::clock_types::epoch(evaluate(input, row, parameters, context)?)?
        }
        Kind::ScalarOutput(function, input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Float4(x) if *function == super::functions::Function::Float4Send => {
                Value::Bytes(x.get().to_be_bytes().to_vec())
            }
            Value::Tid(b, o) if *function == super::functions::Function::TidSend => {
                Value::Bytes(super::tid::binary(b, o))
            }
            Value::Tid(b, o) => Value::Text(format!("({b},{o})")),
            _ => return Err(SqlError::new("XX000", "invalid tid operand")),
        },
        Kind::IntegerNot(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(n) => Value::Integer(!n),
            _ => return Err(SqlError::new("XX000", "invalid integer complement operand")),
        },
        Kind::MacFunction(function, input) => {
            super::mac::unary(*function, evaluate(input, row, parameters, context)?)?
        }
        Kind::GeometryProperty(function, input) => {
            super::geometry::property(*function, evaluate(input, row, parameters, context)?)?
        }
        Kind::PathFunction(function, input) => {
            super::path::evaluate(*function, evaluate(input, row, parameters, context)?)?
        }
        Kind::Masklen(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Inet(ip) => Value::Integer(i64::from(ip.masklen())),
            _ => return Err(SqlError::new("XX000", "invalid masklen operand")),
        },
        Kind::Md5(input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Text(text) => Value::Text(super::functions::md5_hex(text.as_bytes())),
            Value::Bytes(bytes) => Value::Text(super::functions::md5_hex(&bytes)),
            _ => return Err(SqlError::new("XX000", "invalid md5 argument")),
        },
        Kind::CaseMap(op, input) => match evaluate(input, row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Text(text) => Value::Text(super::collation::locale(input.ty).apply(*op, &text)),
            _ => return Err(SqlError::new("XX000", "invalid case conversion argument")),
        },
        Kind::CharLength(input, unit) => {
            let characters = *unit == LengthUnit::Characters;
            let len = match evaluate(input, row, parameters, context)? {
                Value::Null => return Ok(Value::Null),
                Value::RawText(b) if characters => super::raw_text::length(&b)?,
                Value::RawText(b) | Value::Bytes(b) => b.len(),
                Value::Text(text) if characters => text.chars().count(),
                Value::Text(text) => text.len(),
                _ => return Err(SqlError::new("XX000", "invalid char_length argument")),
            };
            let scale = if *unit == LengthUnit::Bits { 8 } else { 1 };
            let size = i32::try_from(len)
                .ok()
                .and_then(|n| n.checked_mul(scale))
                .ok_or_else(|| SqlError::new("22003", "integer out of range"))?;
            Value::Integer(i64::from(size))
        }
        Kind::IndexDefinition(args) => {
            let values = args
                .iter()
                .map(|arg| evaluate(arg, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::column_functions::definition(&values, context)?
        }
        Kind::Subscripts(source, projection, descending) => super::engine::subscripts::evaluate(
            source,
            projection,
            *descending,
            row,
            parameters,
            context,
        )?,
        Kind::Geometry(function, a, b) => super::geometry::evaluate(
            *function,
            evaluate(a, row, parameters, context)?,
            evaluate(b, row, parameters, context)?,
        )?,
        Kind::Encoding(function, a, b) => super::encoding::evaluate(
            *function,
            evaluate(a, row, parameters, context)?,
            evaluate(b, row, parameters, context)?,
        )?,
        Kind::TextSearch(function, a, b) => super::tsvector::search::evaluate(
            context,
            *function,
            evaluate(a, row, parameters, context)?,
            evaluate(b, row, parameters, context)?,
        )?,
        Kind::ColumnFunction(
            f @ (super::functions::Function::RoutineIsVisible
            | super::functions::Function::RoutineArguments
            | super::functions::Function::RoutineResult
            | super::functions::Function::RoutineDefinition),
            args,
        ) => match evaluate(&args[0], row, parameters, context)? {
            Value::Null => Value::Null,
            Value::Integer(id) => super::aggregate_catalog::describe(id as u32, *f, context)?,
            _ => return Err(SqlError::new("XX000", "expected function OID")),
        },
        Kind::ColumnFunction(super::functions::Function::StatisticsColumns, args) => {
            match evaluate(&args[0], row, parameters, context)? {
                Value::Null => Value::Null,
                Value::Integer(id) => context
                    .relations
                    .and_then(|r| r.statistics_columns.get(&(id as u32)))
                    .cloned()
                    .map_or(Value::Null, Value::Text),
                _ => return Err(SqlError::new("XX000", "expected a statistics object OID")),
            }
        }
        Kind::ColumnFunction(
            function @ (super::functions::Function::IndexAmProperty
            | super::functions::Function::IndexProperty
            | super::functions::Function::IndexColumnProperty),
            args,
        ) => {
            let values = args
                .iter()
                .map(|a| evaluate(a, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            super::index_properties::evaluate(*function, &values, context)?
        }
        Kind::ColumnFunction(function, args) => {
            let eval = |arg| evaluate(arg, row, parameters, context);
            let a = eval(&args[0])?;
            let b = eval(&args[1])?;
            let pretty = args.get(2).map(eval).transpose()?;
            super::column_functions::evaluate(*function, a, b, pretty, context)?
        }
        Kind::ArrayPosition(array, needle) => super::array_position::evaluate(
            evaluate(array, row, parameters, context)?,
            evaluate(needle, row, parameters, context)?,
        )?,
        Kind::TextLeft(text, count) => match (
            evaluate(text, row, parameters, context)?,
            evaluate(count, row, parameters, context)?,
        ) {
            (Value::Null, _) | (_, Value::Null) => Value::Null,
            (Value::Text(text), Value::Integer(count)) => {
                Value::Text(super::functions::text_left(text, count as i32))
            }
            _ => return Err(SqlError::new("XX000", "invalid left arguments")),
        },
        Kind::Valid(input, datatype) => match (
            evaluate(input, row, parameters, context)?,
            evaluate(datatype, row, parameters, context)?,
        ) {
            (Value::Text(input), Value::Text(datatype)) => {
                if let Some(result) = super::base::validate_widget_input(&input, &datatype, context)
                {
                    return result.map(Value::Bool);
                }
                let ty = super::parser::parse_type_name_with_path(
                    &datatype,
                    context
                        .enums
                        .unwrap_or_else(|| super::enums::empty_registry()),
                    context.search_path,
                )?;
                match cast_context(Value::Text(input), Type::Unknown, ty, false, context) {
                    Err(error)
                        if matches!(ty, Type::Halfvec(_) | Type::Vector(_))
                            || matches!(error.code, "0A000" | "54001") =>
                    {
                        return Err(error);
                    }
                    result => Value::Bool(result.is_ok()),
                }
            }
            _ => Value::Null,
        },
    };
    Ok(result)
}

pub(super) fn int4_operator(name: &str) -> Option<&'static str> {
    Some(match name {
        "int4mul" => "*",
        "int4pl" => "+",
        "int4mi" => "-",
        "int4div" => "/",
        "int4mod" => "%",
        _ => return None,
    })
}

pub(super) fn array_slice(
    array: Bound,
    indices: [(Bound, &Expr); 2],
    position: usize,
) -> Result<Bound> {
    let ty = array.ty.domain_base();
    if !matches!(ty, Type::Array(_)) {
        return Err(SqlError::new("42804", "cannot slice a non-array type").at(position));
    }
    let mut values = vec![array];
    for (arg, idx) in indices {
        if !matches!(arg.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown) {
            return Err(
                SqlError::new("42804", "array subscript must have type integer").at(idx.position),
            );
        }
        values.push(coerce(arg, Type::Int4)?);
    }
    Ok(Bound {
        ty,
        label: values[0].label.clone(),
        kind: Kind::ArraySlice(values),
    })
}
