mod binary_casts;
mod widget;
pub(super) use binary_casts::BINARY_CASTS;
pub(super) use widget::coordinates as widget_coordinates;

use super::{
    bind::{self, Bound, Kind},
    enums,
    relation::RelationName,
    routines,
    types::*,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub enum Ddl {
    AddAttribute(RelationName, String, Type),
    AlterAttribute(RelationName, String, Type),
    AlterBase(RelationName, TypeOptions),
    CommentType(RelationName, Option<String>),
    Composite(RelationName, Vec<(String, Type)>),
    Typed(Box<super::parser::typed::Typed>),
    Shell(RelationName),
    Incomplete(RelationName, Option<RelationName>, bool),
    Complete(
        RelationName,
        RelationName,
        RelationName,
        Layout,
        Option<String>,
        Option<Preference>,
    ),
    Internal(RelationName, routines::Body, usize, Option<RelationName>),
    Create(Type, Type, MethodSpec, bool),
    Drop(Type, Type),
    DropFunction(RelationName, Option<Vec<Type>>),
    DropType(RelationName, bool),
}

#[derive(Clone, Debug)]
pub enum MethodSpec {
    Binary,
    InOut,
    Function(RelationName, Type),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Layout {
    Varchar,
    Widget,
    Int44,
    VariableBool,
    Text,
    Int4,
    Int8,
}

#[derive(Debug, Clone, Default)]
pub struct TypeOptions {
    pub storage: Option<u8>,
    pub send: Option<RelationName>,
    pub receive: Option<RelationName>,
    pub support: Support,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    pub send: Option<u32>,
    pub receive: Option<u32>,
    pub varchar_mod_in: bool,
    pub varchar_mod_out: bool,
    pub ts_analyze: bool,
    pub raw_subscript: bool,
}
impl Support {
    pub fn empty(&self) -> bool {
        *self == Self::default()
    }
}
impl Definition {
    pub(super) fn codecs(&self) -> impl Iterator<Item = (u32, Internal)> {
        [
            (Some(self.input), Internal::Input),
            (Some(self.output), Internal::Output),
            (self.support.send, Internal::Send),
            (self.support.receive, Internal::Receive),
        ]
        .into_iter()
        .filter_map(|(oid, role)| oid.map(|id| (id, role)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub input: u32,
    pub output: u32,
    pub layout: Layout,
    #[serde(default, skip_serializing_if = "Support::empty")]
    pub support: Support,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preference: Option<Preference>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preference {
    pub category: u8,
    pub preferred: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Method {
    Binary,
    InOut,
    Function(u32, Option<u32>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cast {
    pub source: Type,
    pub target: Type,
    pub method: Method,
    pub implicit: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub row_types: BTreeMap<String, (u32, u32)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub composites: BTreeMap<u32, Vec<(String, Type)>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attribute_changes: BTreeMap<u32, Vec<u64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, u32>,
    pub types: BTreeMap<u32, Option<Definition>>,
    pub casts: BTreeMap<u32, Cast>,
}
impl enums::Registry {
    pub(crate) fn field_size(&self, ty: Type) -> i16 {
        if matches!(ty, Type::Base(_)) {
            if let Ok(layout) = self.base.layout(ty) {
                return layout.size();
            }
        }
        ty.size()
    }
}

impl Layout {
    pub(super) fn size(self) -> i16 {
        match self {
            Self::Varchar | Self::Text | Self::VariableBool => -1,
            Self::Int4 => 4,
            Self::Int8 => 8,
            Self::Widget => 24,
            Self::Int44 => 16,
        }
    }
}

// Fixed-width estimates use int4. Heap cells with text payloads carry their own length.
pub(super) fn column_size(ty: Type) -> i16 {
    if matches!(ty, Type::Base(_)) {
        Layout::Int4.size()
    } else {
        ty.size()
    }
}

impl Registry {
    pub fn empty(&self) -> bool {
        self.types.is_empty()
            && self.casts.is_empty()
            && self.row_types.is_empty()
            && self.composites.is_empty()
            && self.attribute_changes.is_empty()
            && self.tables.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.types.len() * 160
            + self
                .types
                .values()
                .flatten()
                .filter_map(|d| d.default.as_ref())
                .map(String::len)
                .sum::<usize>()
            + self.casts.len() * 256
            + self
                .attribute_changes
                .values()
                .map(|v| 128 + v.len() * 8)
                .sum::<usize>()
            + self.row_types.len() * 160
            + self.tables.len() * 160
            + self
                .composites
                .values()
                .map(|f| 128 + f.len() * 160)
                .sum::<usize>()
    }
    pub fn find(&self, from: Type, to: Type) -> Option<(u32, Cast)> {
        self.casts
            .iter()
            .find(|(_, c)| c.source == from && c.target == to)
            .map(|(id, c)| (*id, *c))
    }
    pub(super) fn check_column(&self, ty: Type) -> Result<()> {
        if matches!(ty, Type::Base(_))
            && matches!(self.layout(ty)?, Layout::Int8 | Layout::VariableBool)
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported base type column layout",
            ));
        }
        Ok(())
    }
    pub fn default_literal(&self, ty: Type) -> Option<&str> {
        let Type::Base(id) = ty else { return None };
        self.types.get(&id)?.as_ref()?.default.as_deref()
    }
    pub fn default_value(&self, ty: Type) -> Result<Value> {
        match self.default_literal(ty) {
            Some(text) => input(self.layout(ty)?, text.to_owned()),
            None => Ok(Value::Null),
        }
    }
    pub fn layout(&self, ty: Type) -> Result<Layout> {
        match ty {
            Type::Base(id) => self
                .types
                .get(&id)
                .and_then(|v| v.as_ref())
                .map(|v| v.layout)
                .ok_or_else(|| SqlError::new("42704", "type is not yet defined")),
            Type::Text => Ok(Layout::Text),
            Type::Float4 | Type::Int4 => Ok(Layout::Int4),
            Type::Float8 | Type::Int8 => Ok(Layout::Int8),
            _ => Err(SqlError::new(
                "0A000",
                "unsupported base type cast endpoint",
            )),
        }
    }
}

pub fn name(ty: Type, types: &enums::Registry) -> String {
    if let Type::Array(super::array::Element::Composite(oid, _)) = ty {
        return format!("{}[]", name(Type::Composite(oid), types));
    }
    if let Type::Base(oid) | Type::Composite(oid) = ty {
        if let Some((name, _)) = types.base.row_types.iter().find(|(_, pair)| pair.1 == oid) {
            return super::regclass::quote(name);
        }
        if let Some(d) = types.definitions.get(&oid) {
            let name = super::regclass::quote(&d.name);
            return match &d.composite_schema {
                Some(schema) => format!("{}.{name}", super::regclass::quote(schema)),
                None => name,
            };
        }
    }
    ty.display_name().to_owned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Internal {
    Input,
    Output,
    Send,
    Receive,
    HashInt4,
    Lower,
}

pub(super) fn internal(body: &str, sig: &routines::Signature) -> Result<(u32, Layout, Internal)> {
    let invalid = || {
        SqlError::new(
            "0A000",
            "unsupported internal base type function or signature",
        )
    };
    if !sig.strict
        || sig.setof
        || !sig.outputs.is_empty()
        || sig.volatility
            != if matches!(body, "varcharsend" | "varcharrecv") {
                b's'
            } else {
                b'i'
            }
        || sig.plpgsql
        || sig.return_body
        || sig.leakproof
    {
        return Err(invalid());
    }
    if sig.module.is_some() {
        return match (body, sig.types().as_slice(), sig.result) {
            ("int44in", [Type::Cstring], Type::Base(id)) => {
                Ok((id, Layout::Int44, Internal::Input))
            }
            ("int44out", [Type::Base(id)], Type::Cstring) => {
                Ok((*id, Layout::Int44, Internal::Output))
            }
            ("widget_in", [Type::Cstring], Type::Base(oid)) => {
                Ok((oid, Layout::Widget, Internal::Input))
            }
            ("widget_out", [Type::Base(oid)], Type::Cstring) => {
                Ok((*oid, Layout::Widget, Internal::Output))
            }
            _ => Err(invalid()),
        };
    }
    match (body, sig.types().as_slice(), sig.result) {
        ("lower", [Type::Text], Type::Base(id)) => Ok((id, Layout::Varchar, Internal::Lower)),
        ("lower", [Type::Base(id)], Type::Base(result)) if id == &result => {
            Ok((*id, Layout::Varchar, Internal::Lower))
        }
        ("varcharsend", [Type::Base(id)], Type::Bytea) => {
            Ok((*id, Layout::Varchar, Internal::Send))
        }
        ("varcharrecv", [Type::Internal, Type::Oid, Type::Int4], Type::Base(id)) => {
            Ok((id, Layout::Varchar, Internal::Receive))
        }
        ("boolin", [Type::Cstring], Type::Base(oid)) => {
            Ok((oid, Layout::VariableBool, Internal::Input))
        }
        ("boolout", [Type::Base(oid)], Type::Cstring) => {
            Ok((*oid, Layout::VariableBool, Internal::Output))
        }
        ("varcharin", [Type::Cstring, Type::Oid, Type::Int4], Type::Base(id)) => {
            Ok((id, Layout::Varchar, Internal::Input))
        }
        ("varcharout", [Type::Base(id)], Type::Cstring) => {
            Ok((*id, Layout::Varchar, Internal::Output))
        }
        ("textin", [Type::Cstring], Type::Base(oid)) => Ok((oid, Layout::Text, Internal::Input)),
        ("textout", [Type::Base(oid)], Type::Cstring) => Ok((*oid, Layout::Text, Internal::Output)),
        ("int8in", [Type::Cstring], Type::Base(oid)) => Ok((oid, Layout::Int8, Internal::Input)),
        ("int8out", [Type::Base(oid)], Type::Cstring) => Ok((*oid, Layout::Int8, Internal::Output)),
        ("int4in", [Type::Cstring], Type::Base(oid)) => Ok((oid, Layout::Int4, Internal::Input)),
        ("hashint4", [Type::Base(oid)], Type::Int4) => Ok((*oid, Layout::Int4, Internal::HashInt4)),
        ("int4out", [Type::Base(oid)], Type::Cstring) => Ok((*oid, Layout::Int4, Internal::Output)),
        _ => Err(invalid()),
    }
}

// The regression module raises errors directly. Array framing remains soft.
pub(super) fn validate_widget_input(
    text: &str,
    name: &str,
    context: EvaluationContext,
) -> Option<Result<bool>> {
    let types = context.enums?;
    if !types
        .base
        .types
        .values()
        .flatten()
        .any(|d| d.layout == Layout::Widget)
    {
        return None;
    }
    if !types.row_columns.is_empty()
        && let Ok(relation) = super::parser::parse_relation_name(name)
        && matches!(relation.schema.as_deref(), None | Some("pg_temp"))
        && let Some(fields) = types.row_columns.get(&relation.name)
        && !fields.is_empty()
        && fields.iter().all(|(_, ty)| {
            matches!(ty, Type::Base(_)) && matches!(types.base.layout(*ty), Ok(Layout::Widget))
        })
    {
        return Some(widget::validate_row(text, fields.len()));
    }
    let element = name.trim_end().strip_suffix("[]");
    let ty = super::parser::parse_type_name_with_path(
        element.unwrap_or(name),
        types,
        context.search_path,
    )
    .ok()?;
    if !matches!(ty, Type::Base(_)) || !matches!(types.base.layout(ty), Ok(Layout::Widget)) {
        return None;
    }
    if element.is_none() {
        return Some(widget::parse(text).map(|_| true));
    }
    let array = match super::array::input(text, super::array::Element::Text, false, context) {
        Ok(array) => array,
        Err(error) if error.code == "22P02" => return Some(Ok(false)),
        Err(error) => return Some(Err(error)),
    };
    Some(
        array
            .values
            .iter()
            .try_for_each(|v| match v {
                Value::Text(s) => widget::parse(s).map(|_| ()),
                _ => Ok(()),
            })
            .map(|_| true),
    )
}

fn input(layout: Layout, text: String) -> Result<Value> {
    Ok(match layout {
        Layout::Int44 => {
            // The input routine stops at the first unparsed word and zero-fills.
            let mut words = [0i32; 4];
            let mut rest = text.as_str();
            for word in &mut words {
                rest = rest.trim_start();
                let sign = usize::from(rest.starts_with(['+', '-']));
                let len = sign + rest[sign..].bytes().take_while(u8::is_ascii_digit).count();
                if len == sign {
                    break;
                }
                *word = super::integer::input(&rest[..len], Type::Int4)? as i32;
                let Some(next) = rest[len..].strip_prefix(',') else {
                    break;
                };
                rest = next;
            }
            Value::Text(words.map(|n| n.to_string()).join(","))
        }
        Layout::Widget => Value::Text(widget::parse(&text)?),
        Layout::VariableBool => Value::Bool(boolean(&text)?),
        Layout::Text | Layout::Varchar => Value::Text(text),
        Layout::Int8 => Value::Integer(super::integer::input(&text, Type::Int8)?),
        Layout::Int4 => Value::Integer(super::integer::input(&text, Type::Int4)?),
    })
}

pub fn invoke(
    body: &str,
    sig: &routines::Signature,
    values: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let (id, layout, operation) = internal(body, sig)?;
    let registry = &context
        .enums
        .ok_or_else(|| SqlError::new("42704", "missing type registry"))?
        .base;
    if registry.layout(Type::Base(id))? != layout {
        return Err(SqlError::new("42804", "wrong I/O layout"));
    }
    match (operation, values) {
        // A custom, noncollatable argument supplies no input collation.
        (Internal::Lower, [Value::Text(_)]) if matches!(sig.args[0].1, Type::Base(_)) => {
            Err(SqlError::new(
                "42P22",
                "could not determine which collation to use for lower() function",
            )
            .hint("Use the COLLATE clause to set the collation explicitly."))
        }
        (Internal::Lower, [Value::Text(s)]) => Ok(Value::Text(
            super::collation::Locale::C.apply(super::collation::Transform::Lower, s),
        )),
        (Internal::Send, [Value::Text(s)]) => Ok(Value::Bytes(s.as_bytes().to_vec())),
        (
            Internal::Receive,
            [
                Value::Bytes(bytes),
                Value::Integer(_),
                Value::Integer(modifier),
            ],
        ) => {
            let s = std::str::from_utf8(bytes)
                .map_err(|_| SqlError::new("22021", "invalid UTF-8 input"))?;
            if s.contains('\0') {
                return Err(SqlError::new("22021", "invalid zero byte in text"));
            }
            Ok(Value::Text(super::varchar::input(
                s.to_owned(),
                (*modifier >= 4).then_some((*modifier - 4) as u32),
                false,
            )?))
        }
        (Internal::HashInt4, [Value::Integer(n)]) if i32::try_from(*n).is_ok() => Ok(
            Value::Integer(i64::from(super::hash_functions::int(*n, 0) as i32)),
        ),
        (
            Internal::Input,
            [
                Value::Text(text),
                Value::Integer(_),
                Value::Integer(modifier),
            ],
        ) if layout == Layout::Varchar => Ok(Value::Text(super::varchar::input(
            text.clone(),
            (*modifier >= 4).then_some((*modifier - 4) as u32),
            false,
        )?)),
        (Internal::Input, [Value::Text(text)]) => input(layout, text.clone()),
        (Internal::Output, [v]) => Ok(Value::Text(
            v.wire_with_context(context)
                .ok_or_else(|| SqlError::new("XX000", "invalid output value"))?,
        )),
        _ => Err(SqlError::new("XX000", "invalid base type I/O")),
    }
}

pub fn coerce(expr: Bound, target: Type, explicit: bool, context: BindingContext) -> Result<Bound> {
    if expr.ty == target {
        return Ok(expr);
    }
    let types = context
        .enums
        .ok_or_else(|| SqlError::new("42704", "missing base type registry"))?;
    let registry = &types.base;
    let source = expr.ty;
    let fail = || {
        SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                name(source, types),
                name(target, types)
            ),
        )
    };
    if source == Type::Unknown {
        registry.layout(target)?;
        if let Kind::InferredParameter(parameter) = &expr.kind {
            parameter.coerce(target)?;
            return Ok(Bound { ty: target, ..expr });
        }
    } else if let Some((_, cast)) = registry.find(source, target) {
        if !explicit && !cast.implicit {
            return Err(fail());
        }
        if let Method::Function(oid, _) = cast.method {
            let registry = context.routines.ok_or_else(fail)?;
            let d = registry.definitions.get(&oid).ok_or_else(fail)?;
            let bound =
                routines::bind_call(&d.name, std::iter::once((oid, d)), vec![expr], context)?;
            return bind::coerce_with_context(bound, target, context);
        }
    } else if !explicit || !(target == Type::Text || source == Type::Text) {
        return Err(fail());
    }
    Ok(Bound {
        label: expr.label.clone(),
        kind: Kind::Cast(Box::new(expr), explicit),
        ty: target,
    })
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    if source == target || value == Value::Null {
        return Ok(value);
    }
    let registry = &context
        .enums
        .ok_or_else(|| SqlError::new("42704", "missing base type registry"))?
        .base;
    match registry.find(source, target).map(|(_, c)| c.method) {
        Some(Method::Binary) => Ok(match (value, target) {
            (Value::Float8(v), _) => Value::Integer(v.bits() as i64),
            (Value::Integer(v), Type::Float8) => {
                Value::Float8(super::float8::Float8::from_bits(v as u64))
            }
            (Value::Float4(v), _) => Value::Integer(i64::from(v.bits() as i32)),
            (Value::Integer(v), Type::Float4) => {
                Value::Float4(super::float4::Float4::from_bits(v as u32))
            }
            (v, _) => v,
        }),
        Some(Method::InOut) | None
            if source == Type::Unknown
                || explicit && (target == Type::Text || source == Type::Text)
                || registry.find(source, target).is_some() =>
        {
            let text = value
                .wire_with_context(context)
                .ok_or_else(|| SqlError::new("XX000", "invalid base type value"))?;
            if matches!(target, Type::Base(_)) {
                input(registry.layout(target)?, text)
            } else {
                cast_context(Value::Text(text), Type::Unknown, target, true, context)
            }
        }
        _ => Err(SqlError::new("42846", "missing base type conversion")),
    }
}
impl Cast {
    pub fn label(self, types: &enums::Registry) -> String {
        format!(
            "cast from {} to {}",
            name(self.source, types),
            name(self.target, types)
        )
    }
    pub fn dependencies(self) -> Vec<(u32, u32)> {
        let mut deps = Vec::new();
        for t in [self.source, self.target] {
            if let Type::Base(oid) = t {
                deps.push((1247, oid));
            }
        }
        if let Method::Function(f, extra) = self.method {
            deps.push((1255, f));
            if let Some(oid) = extra {
                deps.push((2605, oid));
            }
        }
        deps
    }
}
pub fn describe(class: i64, obj: i64, sub: i64, context: EvaluationContext) -> Result<Value> {
    let err = || SqlError::new("0A000", "unsupported object description");
    let types = context.enums.ok_or_else(err)?;
    let id = obj as u32;
    if class == 2606 && sub == 0 {
        let r = context.relations.ok_or_else(err)?;
        let (key, owner) = r.constraint_owners.get(&id).ok_or_else(err)?;
        let table = super::regclass::output_with_path(*owner, Some(r), context.search_path);
        return Ok(Value::Text(format!(
            "constraint {} on table {table}",
            super::regclass::quote(key)
        )));
    }
    if class == 1259 {
        let r = context.relations.ok_or_else(err)?;
        let name = super::regclass::output_with_path(id, Some(r), context.search_path);
        if sub == 0 && r.materialized_views.contains(&id) {
            return Ok(Value::Text(format!("materialized view {name}")));
        }
        if let Some(columns) = r.table_columns.get(&id) {
            return Ok(Value::Text(if sub == 0 {
                format!("table {name}")
            } else {
                let col = columns.get(&(sub as usize)).ok_or_else(err)?;
                format!("column {} of table {name}", super::regclass::quote(col))
            }));
        }
        if sub == 0 && r.indexes.entries.contains_key(&id) {
            return Ok(Value::Text(format!("index {name}")));
        }
    }
    if sub != 0 {
        return Err(err());
    }
    Ok(Value::Text(match class {
        2601 => {
            let name = super::type_metadata::ACCESS_METHODS
                .iter()
                .find_map(|m| (m.0 == id).then_some(m.1))
                .or_else(|| {
                    context
                        .relations?
                        .access_methods
                        .get(&id)
                        .map(String::as_str)
                })
                .ok_or_else(err)?;
            format!("access method {name}")
        }
        2615 if id == 2200 => "schema public".to_string(),
        2615 => {
            let (name, _) = context
                .relations
                .ok_or_else(err)?
                .schema_oids
                .iter()
                .find(|(_, n)| **n == id)
                .ok_or_else(err)?;
            format!("schema {}", super::regclass::quote(name))
        }
        2617 => format!(
            "operator {}",
            context
                .routines
                .and_then(|r| r.operators.get(&id))
                .ok_or_else(err)?
                .signature()
        ),
        2605 => types.base.casts.get(&id).ok_or_else(err)?.label(types),
        1247 if types.base.types.contains_key(&id) => {
            format!("type {}", name(Type::Base(id), types))
        }
        1255 => {
            let f = context
                .routines
                .and_then(|r| r.definitions.get(&id))
                .ok_or_else(err)?;
            format!(
                "function {}({})",
                super::regclass::quote(&f.name),
                f.types()
                    .iter()
                    .map(|t| name(*t, types))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        _ => return Err(err()),
    }))
}
