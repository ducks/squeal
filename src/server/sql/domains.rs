use super::types::*;
mod container;
mod row_default;
pub use container::ContainerCheck;
pub use row_default::RowDefault;

#[derive(Clone, Debug, Default)]
pub struct Checks {
    pub not_null: bool,
    pub row_default: Option<RowDefault>,
    pub range: Option<RangeCheck>,
    pub function: Option<super::relation::RelationName>,
    pub container: Vec<ContainerCheck>,
}

// The local namespace and type identities follow the pinned initdb build.
// Other installations assign different OIDs to information_schema objects.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Domain {
    UserEnum(u32, u32),
    UserComposite(u32, u32),
    UserBase(u32, u32),
    UserText(u32),
    UserVarchar(u32),
    UserBool(u32),
    UserDate(u32),
    UserInt4(u32),
    UserInt4Range(u32),
    UserInt4MultiRange(u32),
    UserTsVector(u32),
    UserUuid(u32),
    UserIntArray(u32),
    CardinalNumber,
    CharacterData,
    SqlIdentifier,
    TimeStamp,
    YesOrNo,
}
use Domain::*;
pub const ALL: [Domain; 5] = [
    CardinalNumber,
    CharacterData,
    SqlIdentifier,
    TimeStamp,
    YesOrNo,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Comparison {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeCheck {
    pub upper: bool,
    pub operator: Comparison,
    pub limit: i32,
}

impl RangeCheck {
    fn accepts(self, parts: &[super::int4range::Int4Range]) -> bool {
        // Normalization puts the outer bounds on the first and last components.
        // A missing endpoint or empty input produces SQL NULL, which passes CHECK.
        let outer = if self.upper {
            parts.last()
        } else {
            parts.first()
        };
        let Some(bound) = outer
            .and_then(|range| range.endpoints())
            .and_then(|(lo, hi)| if self.upper { hi } else { lo })
        else {
            return true;
        };
        self.operator.accepts(bound.into(), self.limit.into())
    }
}

impl Comparison {
    fn accepts(self, bound: i64, limit: i64) -> bool {
        match self {
            Comparison::Less => bound < limit,
            Comparison::LessEqual => bound <= limit,
            Comparison::Greater => bound > limit,
            Comparison::GreaterEqual => bound >= limit,
        }
    }
}

impl Checks {
    pub(super) fn container_expr(
        &mut self,
        expr: &super::parser::Expr,
        base: Type,
        registry: Option<&super::enums::Registry>,
    ) -> Result<()> {
        ContainerCheck::compile(expr, base, registry, &mut self.container)
    }
}

fn registered_name(d: &super::enums::Definition) -> String {
    let name = super::regclass::quote(&d.name);
    if let Some(schema) = &d.composite_schema {
        format!("{}.{name}", super::regclass::quote(schema))
    } else {
        name
    }
}
pub(super) fn registered_violation(d: &super::enums::Definition) -> SqlError {
    named_violation(&registered_name(d), &d.name)
}

pub(super) fn violation(name: &str) -> SqlError {
    named_violation(name, name)
}

fn named_violation(display: &str, name: &str) -> SqlError {
    let constraint = format!("{name}_check");
    let mut error = SqlError::new(
        "23514",
        format!(r#"value for domain {display} violates check constraint "{constraint}""#),
    );
    error.constraint = Some(constraint.into());
    error
}

impl Domain {
    pub fn oid(self) -> i32 {
        match self {
            CardinalNumber => 12437,
            CharacterData => 12440,
            SqlIdentifier => 12442,
            TimeStamp => 12448,
            YesOrNo => 12450,
            UserEnum(oid, _)
            | UserComposite(oid, _)
            | UserBase(oid, _)
            | UserBool(oid)
            | UserInt4(oid)
            | UserInt4Range(oid)
            | UserInt4MultiRange(oid)
            | UserTsVector(oid)
            | UserUuid(oid)
            | UserDate(oid)
            | UserVarchar(oid)
            | UserText(oid)
            | UserIntArray(oid) => oid as i32,
        }
    }
    pub fn array_oid(self) -> i32 {
        match self {
            UserEnum(oid, _)
            | UserComposite(oid, _)
            | UserBase(oid, _)
            | UserBool(oid)
            | UserInt4(oid)
            | UserInt4Range(oid)
            | UserInt4MultiRange(oid)
            | UserTsVector(oid)
            | UserUuid(oid)
            | UserDate(oid)
            | UserVarchar(oid)
            | UserText(oid)
            | UserIntArray(oid) => oid.wrapping_add(1) as i32,
            _ => self.oid() - 1,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            UserEnum(..)
            | UserComposite(..)
            | UserBase(..)
            | UserBool(_)
            | UserInt4(_)
            | UserInt4Range(_)
            | UserInt4MultiRange(_)
            | UserTsVector(_)
            | UserUuid(_)
            | UserDate(_)
            | UserVarchar(_)
            | UserText(_)
            | UserIntArray(_) => "domain",
            CardinalNumber => "cardinal_number",
            CharacterData => "character_data",
            SqlIdentifier => "sql_identifier",
            TimeStamp => "time_stamp",
            YesOrNo => "yes_or_no",
        }
    }
    pub fn array_name(self) -> &'static str {
        match self {
            UserEnum(..)
            | UserComposite(..)
            | UserBase(..)
            | UserBool(_)
            | UserInt4(_)
            | UserInt4Range(_)
            | UserInt4MultiRange(_)
            | UserTsVector(_)
            | UserUuid(_)
            | UserDate(_)
            | UserVarchar(_)
            | UserText(_)
            | UserIntArray(_) => "_domain",
            CardinalNumber => "_cardinal_number",
            CharacterData => "_character_data",
            SqlIdentifier => "_sql_identifier",
            TimeStamp => "_time_stamp",
            YesOrNo => "_yes_or_no",
        }
    }
    pub fn array_display_name(self) -> &'static str {
        match self {
            UserEnum(..)
            | UserComposite(..)
            | UserBase(..)
            | UserBool(_)
            | UserInt4(_)
            | UserInt4Range(_)
            | UserInt4MultiRange(_)
            | UserTsVector(_)
            | UserUuid(_)
            | UserDate(_)
            | UserVarchar(_)
            | UserText(_)
            | UserIntArray(_) => "domain[]",
            CardinalNumber => "information_schema.cardinal_number[]",
            CharacterData => "information_schema.character_data[]",
            SqlIdentifier => "information_schema.sql_identifier[]",
            TimeStamp => "information_schema.time_stamp[]",
            YesOrNo => "information_schema.yes_or_no[]",
        }
    }
    pub fn base(self) -> Type {
        match self {
            UserComposite(_, id) => Type::Composite(id),
            UserBase(_, id) => Type::Base(id),
            UserEnum(_, base) => Type::Enum(base),
            UserText(_) => Type::Text,
            UserBool(_) => Type::Bool,
            UserDate(_) => Type::Date,
            UserInt4(_) => Type::Int4,
            UserInt4Range(_) => Type::Int4Range,
            UserInt4MultiRange(_) => Type::Int4MultiRange,
            UserTsVector(_) => Type::TsVector,
            UserUuid(_) => Type::Uuid,
            UserVarchar(_) => Type::Varchar(None),
            UserIntArray(_) => Type::Array(super::array::Element::Int4),
            CardinalNumber => Type::Int4,
            CharacterData => Type::Varchar(None),
            SqlIdentifier => Type::Name,
            TimeStamp => Type::Timestamptz(Some(2)),
            YesOrNo => Type::Varchar(Some(3)),
        }
    }
    // Function checks run on conversion. Recovery validates the function
    // identity and signature without re-executing potentially volatile SQL.
    pub(super) fn check_function(self, value: &Value, context: EvaluationContext) -> Result<()> {
        let UserUuid(id) = self else { return Ok(()) };
        let d = context
            .enums
            .and_then(|r| r.definitions.get(&id))
            .ok_or_else(|| SqlError::new("42704", "missing uuid domain"))?;
        if let Some(oid) = d.uuid_check {
            if super::routines::Call::uuid_check(oid, value, context)? == Value::Bool(false) {
                return Err(registered_violation(d));
            }
        }
        Ok(())
    }

    pub fn check_registered(
        self,
        value: &Value,
        enums: Option<&super::enums::Registry>,
    ) -> Result<()> {
        if let UserIntArray(id) | UserComposite(id, _) | UserInt4(id) | UserText(id) = self {
            let definition = enums
                .and_then(|r| r.definitions.get(&id))
                .ok_or_else(|| SqlError::new("42704", "missing domain definition"))?;
            if definition.domain_not_null && matches!(value, Value::Null) {
                return Err(SqlError::new(
                    "23502",
                    format!(
                        "domain {} does not allow null values",
                        registered_name(definition)
                    ),
                ));
            }
            if !definition
                .container_checks
                .iter()
                .all(|check| check.accepts(value))
            {
                return Err(registered_violation(definition));
            }
        }
        if let UserInt4Range(id) | UserInt4MultiRange(id) = self {
            let parts = match (self, value) {
                (_, Value::Null) => return Ok(()),
                (UserInt4Range(_), Value::Int4Range(range)) => std::slice::from_ref(range),
                (UserInt4MultiRange(_), Value::Int4MultiRange(m)) => m.parts(),
                _ => return Err(SqlError::new("XX000", "invalid range domain value")),
            };
            let definition = enums
                .and_then(|r| r.definitions.get(&id))
                .ok_or_else(|| SqlError::new("42704", "missing range domain"))?;
            if definition
                .range_check
                .is_some_and(|check| !check.accepts(parts))
            {
                return Err(violation(&definition.name));
            }
        }
        if let (UserEnum(id, base), Value::Enum(v)) = (self, value) {
            let missing = || SqlError::new("42704", "missing enum domain");
            let registry = enums.ok_or_else(missing)?;
            let d = registry.definitions.get(&id).ok_or_else(missing)?;
            let (_, allowed) = d.enum_domain.as_ref().ok_or_else(missing)?;
            let source = registry.definition(base).ok_or_else(missing)?;
            let index = source
                .labels
                .iter()
                .position(|label| *label == v.label)
                .ok_or_else(missing)?;
            if !allowed.contains(source.label_oids.get(index).ok_or_else(missing)?) {
                return Err(violation(&d.name));
            }
        }
        Ok(())
    }
    pub fn check(self, value: &Value) -> Result<()> {
        let constraint = match (self, value) {
            (CardinalNumber, Value::Integer(n)) if *n < 0 => "cardinal_number_domain_check",
            (YesOrNo, Value::Text(s)) if !matches!(s.as_str(), "YES" | "NO") => "yes_or_no_check",
            _ => return Ok(()),
        };
        let mut error = SqlError::new(
            "23514",
            format!(
                "value for domain information_schema.{} violates check constraint \"{constraint}\"",
                self.name()
            ),
        );
        error.constraint = Some(constraint.to_owned().into());
        Err(error)
    }
}

pub(super) fn check_container(
    ty: Type,
    value: &Value,
    registry: &super::enums::Registry,
) -> Result<()> {
    match (ty, value) {
        (Type::Domain(d @ (UserComposite(..) | UserIntArray(_) | UserInt4(_))), _) => {
            d.check_registered(value, Some(registry))?
        }
        (
            Type::Array(super::array::Element::Domain(d @ (UserComposite(..) | UserInt4(_)))),
            Value::Array(a),
        ) => {
            for item in &a.values {
                if !matches!(item, Value::Null) {
                    d.check_registered(item, Some(registry))?;
                }
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn input(values: &[Value], context: EvaluationContext) -> Result<Value> {
    let [value, Value::Integer(oid), _] = values else {
        return Err(SqlError::new("42804", "missing domain type"));
    };
    let domain = ALL
        .into_iter()
        .find(|d| i64::from(d.oid()) == *oid)
        .or_else(|| context.enums?.domain(*oid as u32))
        .ok_or_else(|| SqlError::new("42804", "type is not a domain"))?;
    let result = cast_context(
        value.clone(),
        Type::Unknown,
        Type::Domain(domain),
        false,
        context,
    )?;
    if result == Value::Null {
        return Ok(result);
    }
    Err(SqlError::new("0A000", "cannot display a value of type any"))
}
