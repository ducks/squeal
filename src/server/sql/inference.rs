use super::bind::{Bound, Kind};
use super::parser::{Expr, ExprKind, Item, Select, Source};
use super::types::*;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug)]
pub struct Context {
    types: Mutex<Vec<Type>>,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub index: usize,
    pub position: usize,
    pub context: Arc<Context>,
}

impl PartialEq for Parameter {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl Context {
    fn lock(&self) -> Result<MutexGuard<'_, Vec<Type>>> {
        self.types
            .lock()
            .map_err(|_| SqlError::new("XX000", "parameter inference state unavailable"))
    }

    pub fn reference(self: &Arc<Self>, number: usize, position: usize) -> Result<Bound> {
        if number == 0 {
            return Err(SqlError::new("42P02", "there is no parameter $0").at(position));
        }
        if number > super::parameters::MAX_PARAMETERS {
            return Err(SqlError::new("54000", "parameter index limit exceeded").at(position));
        }
        let mut types = self.lock()?;
        if types.len() < number {
            types.resize(number, Type::Unknown);
        }
        Ok(Bound {
            ty: types[number - 1],
            kind: Kind::InferredParameter(Parameter {
                index: number - 1,
                position,
                context: self.clone(),
            }),
            label: "?column?".into(),
        })
    }

    pub fn types(&self) -> Result<Vec<Type>> {
        Ok(self.lock()?.clone())
    }

    pub fn resolved_types(&self) -> Result<Vec<Type>> {
        let types = self.types()?;
        if let Some(index) = types.iter().position(|ty| *ty == Type::Unknown) {
            return Err(SqlError::new(
                "42P18",
                format!("could not determine data type of parameter ${}", index + 1),
            ));
        }
        Ok(types)
    }
}

impl Parameter {
    pub fn coerce(&self, target: Type) -> Result<()> {
        let mut types = self.context.lock()?;
        let current = types
            .get_mut(self.index)
            .ok_or_else(|| SqlError::new("XX000", "missing inference slot"))?;
        if *current == Type::Unknown {
            *current = target;
        } else if *current != target {
            return Err(SqlError::new(
                "42P08",
                format!(
                    "inconsistent types deduced for parameter ${}",
                    self.index + 1
                ),
            )
            .detail(format!(
                "{} versus {}",
                current.display_name(),
                target.display_name()
            ))
            .at(self.position));
        }
        Ok(())
    }
}

pub fn attach(select: &mut Select, initial: &[Type]) -> Result<Arc<Context>> {
    let context = new_context(initial)?;
    attach_select(select, &context)?;
    Ok(context)
}

fn new_context(initial: &[Type]) -> Result<Arc<Context>> {
    if initial.len() > super::parameters::MAX_PARAMETERS {
        return Err(SqlError::new("54000", "parameter count limit exceeded"));
    }
    Ok(Arc::new(Context {
        types: Mutex::new(initial.to_vec()),
    }))
}

pub fn attach_rows(rows: &mut [Vec<Expr>], initial: &[Type]) -> Result<Arc<Context>> {
    let context = new_context(initial)?;
    for expr in rows.iter_mut().flatten() {
        annotate(expr, &context, 0)?;
    }
    Ok(context)
}

pub(super) fn attach_select(select: &mut Select, context: &Arc<Context>) -> Result<()> {
    for item in &mut select.items {
        if let Item::Subscripts(query, ..) = item {
            attach_select(query, context)?;
        } else if let Item::Expr(e, _) = item {
            annotate(e, context, 0)?;
        }
    }
    for source in &mut select.sources {
        annotate_source(source, context, 0)?;
    }
    if let Some(e) = &mut select.filter {
        annotate(e, context, 0)?;
    }
    for e in select.group_by.iter_mut().chain(&mut select.having) {
        annotate(e, context, 0)?;
    }
    for query in &mut select.memberships {
        attach_select(query, context)?;
    }
    for (_, arm) in &mut select.unions {
        attach_select(arm, context)?;
    }
    for e in select
        .order
        .iter_mut()
        .map(|(e, _)| e)
        .chain(select.distinct_on.iter_mut())
    {
        annotate(e, context, 0)?;
    }
    if let Some(e) = &mut select.limit {
        annotate(e, context, 0)?;
    }
    if let Some(e) = &mut select.offset {
        annotate(e, context, 0)?;
    }
    Ok(())
}

fn annotate_source(source: &mut Source, context: &Arc<Context>, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(SqlError::new("54000", "join nesting limit exceeded"));
    }
    match source {
        Source::Table(..) | Source::Only(..) | Source::Working(_) => {}
        Source::Derived(query, ..) | Source::Recursive(query, ..) => attach_select(query, context)?,
        Source::Sample(_, _, _, args)
        | Source::TableFunction(_, args, ..)
        | Source::PartitionOrdinal(_, args, ..)
        | Source::Function(_, args)
        | Source::Series(_, args)
        | Source::Subscripts(_, args) => {
            for e in args {
                annotate(e, context, 0)?;
            }
        }
        Source::Using(a, b, ..) => {
            annotate_source(a, context, depth + 1)?;
            annotate_source(b, context, depth + 1)?;
        }
        Source::Join(a, b, on, _) => {
            annotate_source(a, context, depth + 1)?;
            annotate_source(b, context, depth + 1)?;
            annotate(on, context, 0)?;
        }
    }
    Ok(())
}

pub(super) fn annotate(expr: &mut Expr, context: &Arc<Context>, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
    }
    match &mut expr.kind {
        ExprKind::Parameter(index, _) => {
            expr.kind = ExprKind::InferredParameter(*index, context.clone())
        }
        ExprKind::ScalarSelect(_)
        | ExprKind::Default
        | ExprKind::CurrentTimestamp(_)
        | ExprKind::InferredParameter(..)
        | ExprKind::Literal(..)
        | ExprKind::Attribute(..)
        | ExprKind::ExpandedField(..)
        | ExprKind::WholeRow(_)
        | ExprKind::Column(..) => {}
        ExprKind::Cast(e, ..)
        | ExprKind::ExtractEpoch(e)
        | ExprKind::Field(e, _)
        | ExprKind::ReverseNullOrder(e)
        | ExprKind::BitNot(e)
        | ExprKind::UnaryPlus(e)
        | ExprKind::UnaryMinus(e)
        | ExprKind::Not(e)
        | ExprKind::Is(e, ..) => annotate(e, context, depth + 1)?,
        ExprKind::Binary(_, a, b) | ExprKind::ScalarArray(_, a, b, _) => {
            annotate(a, context, depth + 1)?;
            annotate(b, context, depth + 1)?;
        }
        ExprKind::ArrayProbe(left, _) | ExprKind::InSelect(left, ..) => {
            annotate(left, context, depth + 1)?
        }
        ExprKind::In(left, args, _) => {
            annotate(left, context, depth + 1)?;
            for arg in args {
                annotate(arg, context, depth + 1)?;
            }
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
        | ExprKind::MinMax(_, args) => {
            for e in args {
                annotate(e, context, depth + 1)?;
            }
        }
        ExprKind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                annotate(test, context, depth + 1)?;
            }
            for (a, b) in branches {
                annotate(a, context, depth + 1)?;
                annotate(b, context, depth + 1)?;
            }
            annotate(fallback, context, depth + 1)?;
        }
    }
    Ok(())
}

pub fn finish(bound: &mut Bound) -> Result<()> {
    match &mut bound.kind {
        Kind::InferredParameter(parameter) => {
            let expected = parameter.context.lock()?[parameter.index];
            if bound.ty != expected {
                return Err(SqlError::new(
                    "42P08",
                    format!(
                        "could not determine data type of parameter ${}",
                        parameter.index + 1
                    ),
                )
                .at(parameter.position));
            }
            bound.kind = Kind::Parameter(parameter.index);
        }
        Kind::Nextval(_)
        | Kind::TransactionTimestamp(_)
        | Kind::Random
        | Kind::ClockTimestamp
        | Kind::RandomUuid(_)
        | Kind::Parameter(_)
        | Kind::BackendPid
        | Kind::TempNamespace
        | Kind::RowNumber
        | Kind::ScalarSelect(_)
        | Kind::Literal(_)
        | Kind::Column(_) => {}
        Kind::CorrelatedScalar(_, probes, filter) => {
            finish(filter)?;
            for probe in probes {
                finish(probe)?;
            }
        }
        Kind::ScalarArray(plan) => {
            finish(&mut plan.left)?;
            finish(&mut plan.array)?;
            finish(&mut plan.comparison)?;
        }
        Kind::In(plan) => {
            finish(&mut plan.left)?;
            for group in &mut plan.groups {
                for value in &mut group.values {
                    finish(value)?;
                }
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
        | Kind::Is(e, ..) => finish(e)?,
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
            finish(a)?;
            finish(b)?;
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
            for e in args {
                finish(e)?;
            }
        }
        Kind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                finish(test)?;
            }
            for (a, b) in branches {
                finish(a)?;
                finish(b)?;
            }
            finish(fallback)?;
        }
    }
    Ok(())
}
