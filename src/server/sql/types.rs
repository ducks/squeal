#[derive(Debug, Clone, PartialEq)]
pub struct SqlError {
    pub info: bool,
    pub warning: bool,
    pub code: &'static str,
    pub message: String,
    pub position: Option<usize>,
    pub hint: Option<Box<str>>,
    pub detail: Option<Box<str>>,
    pub context: Option<Box<str>>,
    pub constraint: Option<std::sync::Arc<String>>,
}
pub type Result<T> = std::result::Result<T, SqlError>;

#[derive(Clone, Copy, Debug)]
pub struct EvaluationContext<'a> {
    pub(crate) restricted: bool,
    pub(crate) path_text: Option<&'a str>,
    pub(crate) default_method: Option<&'a str>,
    pub(crate) portals: Option<&'a super::transaction::cursors::Frame<'a>>,
    pub(crate) objects: Option<&'a super::large_object::Frame>,
    pub(crate) resolver: Option<super::engine::currtid::Resolver<'a>>,
    pub(crate) backend_pid: i32,
    pub(crate) temp_namespace: u32,
    pub(crate) isolation: super::parser::Isolation,
    pub(crate) role_oid: Option<u32>,
    pub(crate) scans: super::settings::ScanSettings,
    pub(crate) sql_depth: u8,
    pub(crate) txid: Option<&'a super::txid::Transaction>,
    pub(crate) dynamic: Option<&'a super::engine::dynamic::Frame<'a>>,
    pub(crate) sql_calls: Option<&'a std::sync::atomic::AtomicUsize>,
    pub(crate) row_number: Option<i64>,
    pub(crate) working_rows: Option<&'a [Vec<Value>]>,
    pub(crate) memberships: Option<&'a super::engine::membership::Inputs<'a>>,
    pub search_path: super::SearchPath,
    pub timezone: super::timezone::TimeZone,
    pub(crate) statement_deadline: Option<tokio::time::Instant>,
    pub statement_timestamp: Option<i64>,
    pub transaction_timestamp: Option<i64>,
    pub relations: Option<&'a super::regclass::RelationNames>,
    pub enums: Option<&'a super::enums::Registry>,
    pub bytea_escape: bool,
    pub iso_interval: bool,
    pub abbreviation_set: super::timezone::Abbreviations,
    pub verbose_interval: bool,
    pub standard_interval: bool,
    pub date_order: super::date::Order,
    pub date_style: super::date::Style,
    pub extra_float_digits: i8,
    pub allow_in_place_tablespaces: bool,
    pub check_function_bodies: bool,
    pub(crate) self_grant: u8,
    pub(crate) password_policy: super::password::Policy,
    pub routines: Option<&'a super::routines::Registry>,
}
impl Default for EvaluationContext<'_> {
    fn default() -> Self {
        Self {
            objects: None,
            resolver: None,
            backend_pid: 0,
            temp_namespace: 0,
            isolation: Default::default(),
            role_oid: None,
            working_rows: None,
            sql_depth: 0,
            txid: None,
            restricted: false,
            path_text: None,
            default_method: None,
            portals: None,
            dynamic: None,
            sql_calls: None,
            row_number: None,
            memberships: None,
            search_path: super::SearchPath::default(),
            timezone: super::timezone::TimeZone::default(),
            relations: None,
            enums: None,
            statement_deadline: None,
            statement_timestamp: None,
            transaction_timestamp: None,
            bytea_escape: false,
            iso_interval: false,
            abbreviation_set: Default::default(),
            verbose_interval: false,
            standard_interval: false,
            date_order: Default::default(),
            date_style: Default::default(),
            extra_float_digits: 1,
            allow_in_place_tablespaces: false,
            scans: Default::default(),
            check_function_bodies: true,
            self_grant: 0,
            password_policy: Default::default(),
            routines: None,
        }
    }
}
pub(super) fn check_deadline(deadline: Option<tokio::time::Instant>) -> Result<()> {
    if deadline.is_some_and(|deadline| tokio::time::Instant::now() >= deadline) {
        return Err(SqlError::statement_timeout());
    }
    Ok(())
}

impl<'a> EvaluationContext<'a> {
    pub(super) fn check_timeout(&self) -> Result<()> {
        check_deadline(self.statement_deadline)
    }

    pub(super) fn maintenance(self) -> Self {
        Self {
            restricted: true,
            path_text: Some("pg_catalog, pg_temp"),
            ..self
        }
    }
    // Window positions count qualifying rows before this SELECT's ORDER BY and OFFSET.
    pub(super) fn with_row_number(self, seen: u64) -> Self {
        Self {
            row_number: Some(seen as i64 + 1),
            ..self
        }
    }

    pub fn with_relations<'b>(
        self,
        relations: &'b super::regclass::RelationNames,
    ) -> EvaluationContext<'b>
    where
        'a: 'b,
    {
        EvaluationContext {
            objects: self.objects,
            resolver: self.resolver,
            backend_pid: self.backend_pid,
            temp_namespace: self.temp_namespace,
            isolation: self.isolation,
            role_oid: self.role_oid,
            working_rows: self.working_rows,
            sql_depth: self.sql_depth,
            txid: self.txid,
            restricted: self.restricted,
            path_text: self.path_text,
            default_method: self.default_method,
            portals: self.portals,
            dynamic: self.dynamic,
            sql_calls: self.sql_calls,
            row_number: self.row_number,
            memberships: self.memberships,
            search_path: self.search_path,
            timezone: self.timezone,
            abbreviation_set: self.abbreviation_set,
            verbose_interval: self.verbose_interval,
            standard_interval: self.standard_interval,
            relations: Some(relations),
            enums: Some(&relations.enums),
            statement_deadline: self.statement_deadline,
            statement_timestamp: self.statement_timestamp,
            transaction_timestamp: self.transaction_timestamp,
            bytea_escape: self.bytea_escape,
            iso_interval: self.iso_interval,
            date_order: self.date_order,
            date_style: self.date_style,
            extra_float_digits: self.extra_float_digits,
            allow_in_place_tablespaces: self.allow_in_place_tablespaces,
            scans: self.scans,
            check_function_bodies: self.check_function_bodies,
            self_grant: self.self_grant,
            password_policy: self.password_policy,
            routines: Some(&relations.routines),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BindingContext<'a> {
    pub(super) view_descriptors: bool,
    pub(super) ambiguous_excluded: bool,
    pub(super) conflict_order: &'a [usize],
    pub database: Option<&'a str>,
    pub date_order: super::date::Order,
    pub date_style: super::date::Style,
    pub transaction_timestamp: Option<i64>,
    pub abbreviation_set: super::timezone::Abbreviations,
    pub verbose_interval: bool,
    pub standard_interval: bool,
    pub(super) scalar_sources: &'a [usize],
    pub(super) visible_columns: Option<&'a [usize]>,
    pub(super) local_variables: &'a [super::bind::Column],
    pub(super) working_columns: &'a [super::bind::Column],
    pub(super) membership_types: &'a [Vec<Type>],
    pub search_path: super::SearchPath,
    pub enums: Option<&'a super::enums::Registry>,
    pub timezone: super::timezone::TimeZone,
    pub routines: Option<&'a super::routines::Registry>,
}

impl<'a> BindingContext<'a> {
    pub fn with_enums<'b>(self, enums: &'b super::enums::Registry) -> BindingContext<'b>
    where
        'a: 'b,
    {
        BindingContext {
            scalar_sources: self.scalar_sources,
            visible_columns: self.visible_columns,
            database: self.database,
            local_variables: self.local_variables,
            working_columns: self.working_columns,
            view_descriptors: self.view_descriptors,
            ambiguous_excluded: self.ambiguous_excluded,
            conflict_order: self.conflict_order,
            membership_types: self.membership_types,
            enums: Some(enums),
            search_path: self.search_path,
            timezone: self.timezone,
            date_order: self.date_order,
            date_style: self.date_style,
            transaction_timestamp: self.transaction_timestamp,
            abbreviation_set: self.abbreviation_set,
            verbose_interval: self.verbose_interval,
            standard_interval: self.standard_interval,
            routines: self.routines,
        }
    }
    pub fn without_enums(self) -> BindingContext<'static> {
        BindingContext {
            search_path: self.search_path,
            timezone: self.timezone,
            date_order: self.date_order,
            date_style: self.date_style,
            transaction_timestamp: self.transaction_timestamp,
            abbreviation_set: self.abbreviation_set,
            verbose_interval: self.verbose_interval,
            standard_interval: self.standard_interval,
            routines: None,
            scalar_sources: &[],
            visible_columns: None,
            database: None,
            local_variables: &[],
            working_columns: &[],
            view_descriptors: false,
            ambiguous_excluded: false,
            conflict_order: &[],
            membership_types: &[],
            enums: None,
        }
    }
    pub fn evaluation(self) -> EvaluationContext<'a> {
        EvaluationContext {
            search_path: self.search_path,
            timezone: self.timezone,
            date_order: self.date_order,
            date_style: self.date_style,
            transaction_timestamp: self.transaction_timestamp,
            abbreviation_set: self.abbreviation_set,
            verbose_interval: self.verbose_interval,
            standard_interval: self.standard_interval,
            enums: self.enums,
            routines: self.routines,
            ..EvaluationContext::default()
        }
    }
}

impl<'a> From<EvaluationContext<'a>> for BindingContext<'a> {
    fn from(context: EvaluationContext<'a>) -> Self {
        Self {
            scalar_sources: &[],
            visible_columns: None,
            database: None,
            local_variables: &[],
            working_columns: &[],
            view_descriptors: false,
            ambiguous_excluded: false,
            conflict_order: &[],
            membership_types: &[],
            search_path: context.search_path,
            timezone: context.timezone,
            date_order: context.date_order,
            date_style: context.date_style,
            transaction_timestamp: context.transaction_timestamp,
            abbreviation_set: context.abbreviation_set,
            verbose_interval: context.verbose_interval,
            standard_interval: context.standard_interval,
            enums: context.enums,
            routines: context.routines,
        }
    }
}

impl SqlError {
    pub(super) fn statement_timeout() -> Self {
        Self::new("57014", "canceling statement due to statement timeout")
    }

    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            info: false,
            warning: false,
            message: message.into(),
            position: None,
            hint: None,
            detail: None,
            context: None,
            constraint: None,
        }
    }
    pub(crate) fn offset(mut self, offset: usize) -> Self {
        self.position = self.position.map(|p| p + offset);
        self
    }
    pub fn at(mut self, position: usize) -> Self {
        self.position = Some(position);
        self
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into().into_boxed_str());
        self
    }
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into().into_boxed_str());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Type {
    AclArray,
    AclItem,
    RefCursor,
    Int4MultiRange,
    MultiRange(super::ranges::multirange::MultiKind),
    RegtypeArray,
    Record,
    Array(super::array::Element),
    AnyArray,
    AnyRange,
    AnyMultiRange,
    AnyElement,
    AnyCompatibleRange,
    AnyCompatibleMultiRange,
    AnyCompatibleArray,
    AnyCompatible,
    AnyEnum,
    Any,
    Domain(super::domains::Domain),
    Base(u32),
    Composite(u32),
    Enum(u32),
    Hstore(u32),
    Int4Range,
    Range(super::ranges::Kind),
    Halfvec(super::halfvec_type::HalfvecType),
    Vector(super::vector_type::VectorType),
    Inet,
    Json,
    Jsonb,
    Date,
    Scalar(super::discovery::Kind),
    Bit(Option<u32>),
    Varbit(Option<u32>),
    Bytea,
    Bool,
    Int2,
    Int4,
    Int8,
    Float4,
    Float8,
    Numeric,
    NumericModified { precision: u16, scale: i16 },
    TsVector,
    TsQuery,
    TxidSnapshot,
    PgLsn,
    Uuid,
    Oid,
    Regproc,
    Regclass,
    Registered(super::reg_alias::Alias),
    Regnamespace,
    Regtype,
    Text,
    Collated(super::collation::Locale),
    Varchar(Option<u32>),
    Character(u32),
    TimeModified(u8),
    IntervalModified(i32),
    Timetz(Option<u8>),
    Timestamp(Option<u8>),
    Timestamptz(Option<u8>),
    Name,
    Char,
    PgNodeTree,
    Cstring,
    Void,
    Internal,
    Unknown,
}
impl Type {
    pub const fn legacy_halfvec(dimensions: Option<u16>) -> Self {
        Self::Halfvec(super::halfvec_type::HalfvecType::legacy(dimensions))
    }
    pub fn named(name: &str) -> Result<Self> {
        if let Some(kind) = super::discovery::KINDS
            .into_iter()
            .find(|k| k.name() == name)
        {
            return Ok(Self::Scalar(kind));
        }
        if let Some(kind) = super::ranges::KINDS
            .into_iter()
            .find(|kind| kind.name() == name)
        {
            return Ok(Self::Range(kind));
        }
        if let Some(kind) = super::ranges::multirange::MultiKind::ALL
            .into_iter()
            .find(|k| k.name() == name)
        {
            return Ok(Self::MultiRange(kind));
        }
        if name.starts_with('_') {
            if let Some(element) = super::array::Element::ALL
                .iter()
                .find(|e| !matches!(e, super::array::Element::Domain(_)) && e.name() == name)
            {
                return Ok(Self::Array(*element));
            }
        }
        if let Some(k) = super::reg_alias::named(name) {
            return Ok(Self::Registered(k));
        }
        match name {
            "anyarray" => Ok(Self::AnyArray),
            "anyrange" => Ok(Self::AnyRange),
            "anymultirange" => Ok(Self::AnyMultiRange),
            "anyelement" => Ok(Self::AnyElement),
            "anycompatiblerange" => Ok(Self::AnyCompatibleRange),
            "anycompatiblemultirange" => Ok(Self::AnyCompatibleMultiRange),
            "anycompatiblearray" => Ok(Self::AnyCompatibleArray),
            "anycompatible" => Ok(Self::AnyCompatible),
            "anyenum" => Ok(Self::AnyEnum),
            "refcursor" => Ok(Self::RefCursor),
            "aclitem" => Ok(Self::AclItem),
            "int4multirange" => Ok(Self::Int4MultiRange),
            "int4range" => Ok(Self::Int4Range),
            "json" => Ok(Self::Json),
            "jsonb" => Ok(Self::Jsonb),
            "date" => Ok(Self::Date),
            "inet" => Ok(Self::Inet),
            "bit" => Ok(Self::Bit(None)),
            "varbit" => Ok(Self::Varbit(None)),
            "bytea" => Ok(Self::Bytea),
            "bool" | "boolean" => Ok(Self::Bool),
            "smallint" | "int2" => Ok(Self::Int2),
            "int" | "integer" | "int4" => Ok(Self::Int4),
            "bigint" | "int8" => Ok(Self::Int8),
            "real" | "float4" => Ok(Self::Float4),
            "float8" => Ok(Self::Float8),
            "numeric" | "decimal" => Ok(Self::Numeric),
            "tsvector" => Ok(Self::TsVector),
            "tsquery" => Ok(Self::TsQuery),
            "txid_snapshot" => Ok(Self::TxidSnapshot),
            "pg_lsn" => Ok(Self::PgLsn),
            "uuid" => Ok(Self::Uuid),
            "text" => Ok(Self::Text),
            "timestamp" => Ok(Self::Timestamp(None)),
            "timestamptz" => Ok(Self::Timestamptz(None)),
            "timetz" | "time with time zone" => Ok(Self::Timetz(None)),
            "varchar" => Ok(Self::Varchar(None)),
            "name" => Ok(Self::Name),
            "\"char\"" => Ok(Self::Char),
            "char" => Err(SqlError::new("0A000", "SQL CHAR is not supported")),
            "oid" => Ok(Self::Oid),
            "regproc" => Ok(Self::Regproc),
            "regclass" => Ok(Self::Regclass),
            "regnamespace" => Ok(Self::Regnamespace),
            "regtype" => Ok(Self::Regtype),
            "pg_node_tree" => Ok(Self::PgNodeTree),
            "cstring" => Ok(Self::Cstring),
            _ => Err(SqlError::new(
                "42704",
                format!("type \"{name}\" does not exist"),
            )),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Domain(d) => d.name(),
            Self::Scalar(k) => k.name(),
            Self::Array(element) => element.name(),
            Self::AnyArray => "anyarray",
            Self::AnyRange => "anyrange",
            Self::AnyMultiRange => "anymultirange",
            Self::AnyElement => "anyelement",
            Self::AnyCompatibleRange => "anycompatiblerange",
            Self::AnyCompatibleMultiRange => "anycompatiblemultirange",
            Self::AnyCompatibleArray => "anycompatiblearray",
            Self::AnyCompatible => "anycompatible",
            Self::AnyEnum => "anyenum",
            Self::Base(_) => "base",
            Self::Composite(_) => "record",
            Self::Enum(_) => "enum",
            Self::Hstore(_) => "hstore",
            Self::Int4Range => "int4range",
            Self::AclItem => "aclitem",
            Self::RefCursor => "refcursor",
            Self::Int4MultiRange => "int4multirange",
            Self::MultiRange(kind) => kind.name(),
            Self::Range(kind) => kind.name(),
            Self::Halfvec(_) => "halfvec",
            Self::Vector(_) => "vector",
            Self::Json => "json",
            Self::Jsonb => "jsonb",
            Self::Date => "date",
            Self::Inet => "inet",
            Self::Bit(_) => "bit",
            Self::Varbit(_) => "varbit",
            Self::Bytea => "bytea",
            Self::Bool => "bool",
            Self::Int2 => "int2",
            Self::Int4 => "int4",
            Self::Int8 => "int8",
            Self::Float4 => "float4",
            Self::Float8 => "float8",
            Self::Numeric | Self::NumericModified { .. } => "numeric",
            Self::TsVector => "tsvector",
            Self::TsQuery => "tsquery",
            Self::TxidSnapshot => "txid_snapshot",
            Self::PgLsn => "pg_lsn",
            Self::Uuid => "uuid",
            Self::Oid => "oid",
            Self::Regproc => "regproc",
            Self::Regclass => "regclass",
            Self::Registered(k) => k.name(),
            Self::Regnamespace => "regnamespace",
            Self::Regtype => "regtype",
            Self::Name => "name",
            Self::Char => "char",
            Self::AclArray => "_aclitem",
            Self::RegtypeArray => "_regtype",
            Self::PgNodeTree => "pg_node_tree",
            Self::Cstring => "cstring",
            Self::Record => "record",
            Self::Void => "void",
            Self::Internal => "internal",
            Self::Character(_) => "bpchar",
            Self::TimeModified(_) => "time",
            Self::IntervalModified(_) => "interval",
            Self::Timetz(_) => "timetz",
            Self::Varchar(_) => "varchar",
            Self::Timestamp(_) => "timestamp",
            Self::Timestamptz(_) => "timestamptz",
            Self::Text | Self::Collated(_) | Self::Unknown => "text",
        }
    }
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Domain(d) => d.name(),
            Self::Scalar(k) => k.display_name(),
            Self::Array(element) => element.display_name(),
            Self::AnyArray => "anyarray",
            Self::AnyRange => "anyrange",
            Self::AnyMultiRange => "anymultirange",
            Self::AnyElement => "anyelement",
            Self::AnyCompatibleRange => "anycompatiblerange",
            Self::AnyCompatibleMultiRange => "anycompatiblemultirange",
            Self::AnyCompatibleArray => "anycompatiblearray",
            Self::AnyCompatible => "anycompatible",
            Self::AnyEnum => "anyenum",
            Self::Base(_) => "base",
            Self::Composite(_) => "record",
            Self::Enum(_) => "enum",
            Self::Hstore(_) => "hstore",
            Self::Int4Range => "int4range",
            Self::AclItem => "aclitem",
            Self::RefCursor => "refcursor",
            Self::Int4MultiRange => "int4multirange",
            Self::MultiRange(kind) => kind.name(),
            Self::Range(kind) => kind.name(),
            Self::Halfvec(_) => "halfvec",
            Self::Vector(_) => "vector",
            Self::Json => "json",
            Self::Jsonb => "jsonb",
            Self::Date => "date",
            Self::Inet => "inet",
            Self::Bytea => "bytea",
            Self::Bool => "boolean",
            Self::Int2 => "smallint",
            Self::Int4 => "integer",
            Self::Int8 => "bigint",
            Self::Float4 => "real",
            Self::Float8 => "double precision",
            Self::Numeric | Self::NumericModified { .. } => "numeric",
            Self::TsVector => "tsvector",
            Self::TsQuery => "tsquery",
            Self::TxidSnapshot => "txid_snapshot",
            Self::PgLsn => "pg_lsn",
            Self::Uuid => "uuid",
            Self::Oid => "oid",
            Self::Regproc => "regproc",
            Self::Regclass => "regclass",
            Self::Registered(k) => k.name(),
            Self::Regnamespace => "regnamespace",
            Self::Regtype => "regtype",
            Self::Text | Self::Collated(_) => "text",
            Self::Bit(_) => "bit",
            Self::Varbit(_) => "bit varying",
            Self::Character(_) => "character",
            Self::TimeModified(_) => "time without time zone",
            Self::IntervalModified(_) => "interval",
            Self::Timetz(_) => "time with time zone",
            Self::Varchar(_) => "character varying",
            Self::Timestamp(_) => "timestamp without time zone",
            Self::Timestamptz(_) => "timestamp with time zone",
            Self::Char => "\"char\"",
            Self::Name => "name",
            Self::Unknown => "unknown",
            Self::AclArray => "aclitem[]",
            Self::RegtypeArray => "regtype[]",
            Self::PgNodeTree => "pg_node_tree",
            Self::Cstring => "cstring",
            Self::Record => "record",
            Self::Void => "void",
            Self::Internal => "internal",
        }
    }
    pub fn oid(self) -> i32 {
        match self {
            Self::Any => 2276,
            Self::Domain(d) => d.oid(),
            Self::Scalar(k) => k.oid(),
            Self::Array(element) => element.oid(),
            Self::AnyArray => 2277,
            Self::AnyRange => 3831,
            Self::AnyMultiRange => 4537,
            Self::AnyElement => 2283,
            Self::AnyCompatibleRange => 5080,
            Self::AnyCompatibleMultiRange => 4538,
            Self::AnyCompatibleArray => 5078,
            Self::AnyCompatible => 5077,
            Self::AnyEnum => 3500,
            Self::Composite(oid) | Self::Base(oid) | Self::Enum(oid) | Self::Hstore(oid) => {
                oid as i32
            }
            Self::Int4Range => 3904,
            Self::AclItem => 1033,
            Self::RefCursor => 1790,
            Self::Int4MultiRange => 4451,
            Self::MultiRange(kind) => kind.oid(),
            Self::Range(kind) => kind.oid(),
            // Native extension-compatible type, not a PostgreSQL-wide identity.
            Self::Halfvec(identity) => identity.oid as i32,
            Self::Vector(identity) => identity.oid as i32,
            Self::Json => 114,
            Self::Jsonb => 3802,
            Self::Date => 1082,
            Self::Inet => 869,
            Self::Bit(_) => 1560,
            Self::Varbit(_) => 1562,
            Self::Bytea => 17,
            Self::Bool => 16,
            Self::Int2 => 21,
            Self::Int4 => 23,
            Self::Int8 => 20,
            Self::Float4 => 700,
            Self::Float8 => 701,
            Self::Numeric | Self::NumericModified { .. } => 1700,
            Self::TsVector => 3614,
            Self::TsQuery => 3615,
            Self::TxidSnapshot => 2970,
            Self::PgLsn => 3220,
            Self::Uuid => 2950,
            Self::Oid => 26,
            Self::Regproc => 24,
            Self::Regclass => 2205,
            Self::Registered(k) => k as i32,
            Self::Regnamespace => 4089,
            Self::Regtype => 2206,
            Self::Name => 19,
            Self::Char => 18,
            Self::AclArray => 1034,
            Self::RegtypeArray => 2211,
            Self::PgNodeTree => 194,
            Self::Cstring => 2275,
            Self::Record => 2249,
            Self::Void => 2278,
            Self::Internal => 2281,
            Self::Character(_) => 1042,
            Self::TimeModified(_) => 1083,
            Self::IntervalModified(_) => 1186,
            Self::Timetz(_) => 1266,
            Self::Varchar(_) => 1043,
            Self::Timestamp(_) => 1114,
            Self::Timestamptz(_) => 1184,
            Self::Text | Self::Collated(_) | Self::Unknown => 25,
        }
    }
    pub fn domain_base(self) -> Self {
        if matches!(self, Self::Collated(_)) {
            Self::Text
        } else if let Self::Domain(d) = self {
            d.base()
        } else {
            self
        }
    }
    pub fn size(self) -> i16 {
        match self {
            Self::Any | Self::AnyElement | Self::AnyCompatible | Self::Void => 4,
            Self::Internal => 8,
            Self::Domain(d) => d.base().size(),
            Self::Scalar(k) => k.size(),
            Self::TimeModified(_) => 8,
            Self::IntervalModified(_) => 16,
            Self::Timetz(_) => 12,
            Self::AclItem => 16,
            Self::Bool | Self::Char => 1,
            Self::Int2 => 2,
            Self::Int4
            | Self::Float4
            | Self::Oid
            | Self::Regproc
            | Self::Regclass
            | Self::Registered(_)
            | Self::Regnamespace
            | Self::Regtype
            | Self::Date
            | Self::Enum(_)
            | Self::AnyEnum => 4,
            Self::PgLsn | Self::Int8 | Self::Float8 | Self::Timestamp(_) | Self::Timestamptz(_) => {
                8
            }
            Self::Name => 64,
            Self::Uuid => 16,
            Self::Cstring => -2,
            _ => -1,
        }
    }
    pub fn is_mac(self) -> bool {
        matches!(
            self,
            Self::Scalar(super::discovery::Kind::Macaddr | super::discovery::Kind::Macaddr8)
        )
    }
    pub fn is_bits(self) -> bool {
        matches!(self, Self::Bit(_) | Self::Varbit(_))
    }
    pub fn is_numeric(self) -> bool {
        matches!(self, Self::Numeric | Self::NumericModified { .. })
    }
    pub fn numeric_base(self) -> Self {
        if self.is_numeric() {
            Self::Numeric
        } else {
            self
        }
    }
    pub fn valid_numeric_modifier(self) -> bool {
        if let Self::IntervalModified(m) = self {
            return super::clock_types::valid_modifier(m);
        }
        if let Self::TimeModified(p) | Self::Timetz(Some(p)) = self {
            return p <= 6;
        }
        if let Self::Character(n) = self {
            return (1..=super::varchar::MAX_LENGTH).contains(&n);
        }
        if let Self::Bit(Some(n)) | Self::Varbit(Some(n)) = self {
            return (1..=super::bits::MAX).contains(&n);
        }
        if matches!(self, Self::Vector(identity) if !identity.valid()) {
            return false;
        }
        if matches!(self, Self::Halfvec(identity) if !identity.valid()) {
            return false;
        }
        !matches!(self, Self::NumericModified { precision, scale } if !(1..=1000).contains(&precision) || !(-1000..=1000).contains(&scale))
    }
    pub fn typmod(self) -> i32 {
        match self {
            Self::Array(element) => element.ty().typmod(),
            Self::NumericModified { precision, scale } => {
                ((i32::from(precision) << 16) | (i32::from(scale) & 0x7ff)) + 4
            }
            Self::Bit(Some(n)) | Self::Varbit(Some(n)) => n as i32,
            Self::TimeModified(p) => p as i32,
            Self::IntervalModified(m) => m,
            Self::Timetz(Some(p)) => p as i32,
            Self::Varchar(Some(length)) | Self::Character(length) => length as i32 + 4,
            Self::Halfvec(identity) => identity.dimensions.map_or(-1, i32::from),
            Self::Vector(identity) => identity.dimensions.map_or(-1, i32::from),
            Self::Timestamp(Some(precision)) | Self::Timestamptz(Some(precision)) => {
                precision as i32
            }
            _ => -1,
        }
    }
    pub fn base_type(self) -> Self {
        match self {
            Self::Array(element) => Self::Array(element.base()),
            Self::NumericModified { .. } => Self::Numeric,
            Self::Bit(_) => Self::Bit(None),
            Self::Varbit(_) => Self::Varbit(None),
            Self::Character(_) => Self::Scalar(super::discovery::Kind::Bpchar),
            Self::TimeModified(_) => Self::Scalar(super::discovery::Kind::Time),
            Self::IntervalModified(_) => super::clock_types::INTERVAL,
            Self::Timetz(_) => Self::Timetz(None),
            Self::Varchar(_) => Self::Varchar(None),
            Self::Halfvec(identity) => Self::Halfvec(identity.with_dimensions(None)),
            Self::Vector(identity) => Self::Vector(identity.with_dimensions(None)),
            Self::Timestamp(_) => Self::Timestamp(None),
            Self::Timestamptz(_) => Self::Timestamptz(None),
            _ => self,
        }
    }
    pub fn string_cast_type(self) -> Self {
        match self {
            Self::NumericModified { .. } => Self::Numeric,
            Self::Character(_) => Self::Scalar(super::discovery::Kind::Bpchar),
            Self::TimeModified(_) => Self::Scalar(super::discovery::Kind::Time),
            Self::IntervalModified(_) => super::clock_types::INTERVAL,
            Self::Timetz(_) => Self::Timetz(None),
            Self::Varchar(_) | Self::Collated(_) => Self::Text,
            _ => self,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Record(Box<super::record::Record>),
    GeneratedExpression(Box<(String, String)>),
    Array(Box<super::array::Array>),
    Null,
    Bool(bool),
    Integer(i64),
    Tid(u32, u16),
    Scalar(super::discovery::Kind, String),
    Bits(String),
    Text(String),
    Byte(u8),
    Procedure(u32),
    Registered(super::reg_alias::Alias, u32),
    Namespace(u32),
    TypeOid(u32),
    Relation(u32),
    Timestamp(i64),
    Timestamptz(i64),
    Timetz(super::timetz::TimeTz),
    Float4(super::float4::Float4),
    Float8(super::float8::Float8),
    Numeric(super::numeric::Numeric),
    TsVector(super::tsvector::TsVector),
    TsQuery(super::tsquery::TsQuery),
    PgLsn(u64),
    Uuid(super::uuid::Uuid),
    Halfvec(super::halfvec::HalfVec),
    Vector(super::vector::DenseVector),
    Enum(super::enums::EnumValue),
    Hstore(u32, super::hstore::Hstore),
    Int4Range(super::int4range::Int4Range),
    Int4MultiRange(super::int4range::Int4MultiRange),
    Range(Box<super::ranges::Range>),
    #[serde(with = "super::ranges::multirange::storage")]
    MultiRange(Vec<Value>),
    RawText(Vec<u8>),
    Bytes(Vec<u8>),
    Date(i32),
    Inet(super::inet::Inet),
    Json(String),
    Jsonb(Box<super::jsonb::Jsonb>),
}
impl Value {
    #[cfg(test)]
    pub fn wire(&self) -> Option<String> {
        self.wire_with_context(EvaluationContext::default())
    }
    pub fn wire_with_context(&self, context: EvaluationContext) -> Option<String> {
        match self {
            Self::Tid(b, o) => Some(format!("({b},{o})")),
            Self::GeneratedExpression(pair) => Some(pair.0.clone()),
            Self::Record(value) => Some(value.output(context)),
            Self::Array(value) => Some(super::array::output(value, context)),
            Self::Inet(v) => Some(v.output(false)),
            Self::Jsonb(v) => Some(super::jsonb::output(v)),
            Self::RawText(v) => Some(String::from_utf8_lossy(v).into_owned()),
            Self::Bytes(v) => Some(super::bytea::output(v, context.bytea_escape)),
            Self::Date(v) => Some(super::date::output(*v, context.date_style)),
            Self::Null => None,
            Self::Bool(v) => Some(if *v { "t" } else { "f" }.into()),
            Self::Integer(v) => Some(v.to_string()),
            Self::Numeric(v) => Some(v.output()),
            Self::TsVector(v) => Some(v.output()),
            Self::TsQuery(v) => Some(v.output()),
            Self::PgLsn(v) => Some(super::lsn::output(*v)),
            Self::Timetz(v) => Some(v.output()),
            Self::Uuid(v) => Some(v.output()),
            Self::Halfvec(v) => Some(v.output()),
            Self::Vector(v) => Some(v.output()),
            Self::Enum(v) => Some(v.output()),
            Self::Hstore(_, v) => Some(v.output()),
            Self::Int4Range(v) => Some(v.output()),
            Self::Int4MultiRange(v) => Some(v.output()),
            Self::Range(v) => Some(v.output(context)),
            Self::MultiRange(parts) => Some(super::ranges::multirange::output(parts, context)),
            Self::Float4(v) => Some(super::float4::render(*v, context.extra_float_digits)),
            Self::Float8(v) => Some(super::float8::render(*v, context.extra_float_digits)),
            Self::Scalar(super::discovery::Kind::Interval, v) if context.standard_interval => {
                Some(super::clock_types::standard_interval(v))
            }
            Self::Scalar(super::discovery::Kind::Interval, v) if context.iso_interval => {
                Some(super::clock_types::iso_interval(v))
            }
            Self::Scalar(super::discovery::Kind::Interval, v) if context.verbose_interval => {
                Some(super::clock_types::verbose_zone_interval(v).unwrap_or_else(|_| v.clone()))
            }
            Self::Scalar(k, v)
                if context.extra_float_digits <= 0
                    && matches!(
                        k,
                        super::discovery::Kind::Point
                            | super::discovery::Kind::Box
                            | super::discovery::Kind::Lseg
                            | super::discovery::Kind::Line
                            | super::discovery::Kind::Circle
                            | super::discovery::Kind::Polygon
                            | super::discovery::Kind::Path
                    ) =>
            {
                Some(super::geometry::render(v, context.extra_float_digits))
            }
            Self::Scalar(_, v) | Self::Bits(v) | Self::Text(v) | Self::Json(v) => Some(v.clone()),
            Self::Byte(v) => Some(super::char_type::output(*v)),
            Self::Procedure(v) => Some(super::regproc::output_with_context(*v, context)),
            Self::Registered(k, v) => Some(k.output(*v, context)),
            Self::Namespace(v) => Some(super::regtype::namespace_output(*v, context)),
            Self::TypeOid(v) => Some(super::regtype::output(*v, context)),
            Self::Relation(v) => Some(super::regclass::output_with_context(*v, context)),
            Self::Timestamp(v) => Some(super::timestamp::output(*v, context.date_style)),
            Self::Timestamptz(v) => Some(super::timestamptz::output(
                *v,
                context.timezone,
                context.date_style,
            )),
        }
    }
    pub fn bytes(&self) -> usize {
        match self {
            Self::GeneratedExpression(pair) => pair.0.len() + pair.1.len() + 48,
            Self::Record(value) => value.bytes(),
            Self::Array(value) => super::array::bytes(value),
            Self::Range(v) => v.bytes(),
            Self::Int4MultiRange(m) => m.bytes() + 24,
            Self::MultiRange(parts) => {
                parts.capacity() * std::mem::size_of::<Value>()
                    + parts.iter().map(Value::bytes).sum::<usize>()
            }
            Self::Jsonb(value) => super::jsonb::bytes(value),
            // Charge the worst-case escape representation as well as retained bytes.
            Self::RawText(v) | Self::Bytes(v) => v.len() * 4 + 24,
            Self::Scalar(_, s) | Self::Bits(s) | Self::Text(s) | Self::Json(s) => s.len() + 24,
            Self::Inet(_) => 72,
            Self::Enum(v) => v.bytes(),
            Self::Hstore(_, v) => v.bytes(),
            Self::Numeric(v) => v.bytes(),
            Self::TsVector(v) => v.bytes(),
            Self::TsQuery(v) => v.bytes(),
            Self::Halfvec(v) => v.bytes(),
            Self::Vector(v) => v.bytes(),
            _ => 24,
        }
    }
}

pub fn boolean(input: &str) -> Result<bool> {
    let normalized = input
        .trim_matches(|c| matches!(c, ' ' | '\t'..='\r'))
        .to_ascii_lowercase();
    let value = normalized.as_str();
    if value == "1" {
        return Ok(true);
    }
    if value == "0" {
        return Ok(false);
    }
    if !value.is_empty() {
        let yes = ["true", "yes", "on"]
            .iter()
            .any(|word| word.starts_with(value));
        let no = ["false", "no", "off"]
            .iter()
            .any(|word| word.starts_with(value));
        if yes != no {
            return Ok(yes);
        }
    }
    Err(SqlError::new(
        "22P02",
        format!("invalid input syntax for type boolean: \"{input}\""),
    ))
}

pub fn cast(value: Value, source: Type, target: Type) -> Result<Value> {
    cast_mode(value, source, target, false)
}

pub fn cast_mode(value: Value, source: Type, target: Type, explicit: bool) -> Result<Value> {
    cast_context(
        value,
        source,
        target,
        explicit,
        EvaluationContext::default(),
    )
}

pub fn cast_context(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    let plain = |ty| {
        if matches!(ty, Type::Collated(_)) {
            Type::Text
        } else {
            ty
        }
    };
    let (source, target) = (plain(source), plain(target));
    super::column_functions::validate_cast(source, target)?;
    if source == Type::RegtypeArray && matches!(target, Type::Text | Type::RegtypeArray) {
        return Ok(value);
    }
    if target == Type::RefCursor
        && matches!(
            source,
            Type::Unknown | Type::Text | Type::Name | Type::RefCursor
        )
        || source == Type::RefCursor && target == Type::Text
    {
        return Ok(value);
    }
    if source == Type::Int4Range && target == Type::Int4MultiRange {
        return super::int4range::multirange::Op::Construct.evaluate(&[value]);
    }
    if target == Type::Int4MultiRange && matches!(source, Type::Text | Type::Unknown | Type::Name) {
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(s) => Ok(Value::Int4MultiRange(
                super::int4range::Int4MultiRange::parse(&s)?,
            )),
            _ => Err(SqlError::new("42846", "invalid int4multirange input")),
        };
    }
    if source == Type::Int4MultiRange && target == Type::Text {
        return match value {
            Value::Int4MultiRange(m) => Ok(Value::Text(m.output())),
            Value::Null => Ok(Value::Null),
            _ => Err(SqlError::new("XX000", "invalid multirange value")),
        };
    }
    if target == Type::AclItem && matches!(source, Type::Unknown | Type::Text) {
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(s) => super::acl_functions::input(&s, context),
            _ => Err(SqlError::new("42846", "invalid ACL item input")),
        };
    }
    if matches!(source, Type::AclItem | Type::Int4MultiRange)
        && (target == Type::Text || target == source)
    {
        return Ok(value);
    }
    if source == Type::AclArray && matches!(target, Type::Text | Type::AclArray) {
        return Ok(value);
    }
    if source == Type::PgNodeTree || target == Type::PgNodeTree {
        if source == Type::PgNodeTree && target == Type::Text {
            if let Value::GeneratedExpression(pair) = value {
                return Ok(Value::Text(pair.0));
            }
        }
        if source == Type::PgNodeTree || value == Value::Null {
            return Ok(value);
        }
        return Err(SqlError::new(
            "0A000",
            "cannot accept a value of type pg_node_tree",
        ));
    }
    if matches!(
        target,
        Type::Any
            | Type::AnyElement
            | Type::AnyCompatible
            | Type::AnyCompatibleRange
            | Type::AnyMultiRange
            | Type::AnyCompatibleMultiRange
            | Type::AnyCompatibleArray
    ) {
        return if value == Value::Null {
            Ok(value)
        } else {
            Err(SqlError::new(
                "0A000",
                format!("cannot accept a value of type {}", target.name()),
            ))
        };
    }
    let source = source.domain_base();
    if let Type::Composite(id) = target
        && (source == Type::Unknown || explicit && source == Type::Text)
    {
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(s) => super::record::input(&s, id, context),
            _ => Err(SqlError::new("42846", "expected text for composite input")),
        };
    }
    if matches!(source, Type::Composite(_)) && target == Type::Text && explicit {
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Record(r) => Ok(Value::Text(r.output(context))),
            _ => Err(SqlError::new("42846", "expected a composite value")),
        };
    }
    if source == target && matches!(target, Type::Composite(_)) {
        return Ok(value);
    }
    if let Type::Domain(domain) = target {
        let value = cast_context(value, source, domain.base(), explicit, context)?;
        domain.check(&value)?;
        domain.check_registered(&value, context.enums)?;
        domain.check_function(&value, context)?;
        return Ok(value);
    }
    let source = if matches!(
        source,
        Type::Character(_) | Type::TimeModified(_) | Type::IntervalModified(_)
    ) {
        source.base_type()
    } else {
        source
    };
    if matches!(source, Type::Timestamptz(_))
        && matches!(
            target.base_type(),
            Type::Scalar(super::discovery::Kind::Time) | Type::Timetz(_)
        )
    {
        return super::timetz::from_instant(value, target, context);
    }
    if source == Type::Scalar(super::discovery::Kind::Time)
        && target.base_type() == super::clock_types::INTERVAL
    {
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Scalar(_, text) => {
                super::discovery::Kind::Interval.parse(&text, target.typmod())
            }
            _ => Err(SqlError::new("XX000", "invalid clock value")),
        };
    }
    if matches!(source, Type::Timestamp(_) | Type::Timetz(_))
        && target.base_type() == Type::Scalar(super::discovery::Kind::Time)
    {
        let micros = match value {
            Value::Timestamp(i64::MIN | i64::MAX) | Value::Null => return Ok(Value::Null),
            Value::Timestamp(t) => t.rem_euclid(86_400_000_000),
            Value::Timetz(t) => t.micros,
            _ => return Err(SqlError::new("XX000", "invalid temporal value")),
        };
        let time = super::timestamp::round(micros, target.typmod().try_into().ok())?;
        return Ok(Value::Scalar(
            super::discovery::Kind::Time,
            super::clock_types::format_clock(time.into()),
        ));
    }
    if matches!(source, Type::Timetz(_)) || matches!(target, Type::Timetz(_)) {
        return super::timetz::cast(value, source, target, explicit, context);
    }
    if source == super::clock_types::INTERVAL
        && target.base_type() == Type::Scalar(super::discovery::Kind::Time)
    {
        return super::clock_types::interval_time(value, target.typmod());
    }
    if let Type::IntervalModified(m) = target {
        use super::discovery::Kind::Interval;
        super::discovery::validate_cast(source, target)?;
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(text) => Interval.parse_with_context(&text, m, context),
            Value::Scalar(Interval, text) => Interval.parse(&text, m),
            _ => Err(SqlError::new("XX000", "invalid interval conversion")),
        };
    }
    if let Type::TimeModified(p) = target {
        let time = super::discovery::Kind::Time;
        super::discovery::validate_cast(source, Type::Scalar(time))?;
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(text) | Value::Scalar(super::discovery::Kind::Time, text) => {
                time.parse_with_context(&text, i32::from(p), context)
            }
            _ => Err(SqlError::new("XX000", "invalid time conversion")),
        };
    }
    if let Type::Character(width) = target {
        let text = match value {
            Value::Null => return Ok(Value::Null),
            Value::Scalar(super::discovery::Kind::Bpchar, s) => s,
            value => match cast_context(value, source, Type::Text, false, context)? {
                Value::Text(s) => s,
                _ => return Err(SqlError::new("XX000", "invalid character conversion")),
            },
        };
        return super::varchar::character(text, width, explicit);
    }
    if super::money::has_cast(source, target) {
        return super::money::cast(value, target);
    }
    if matches!(source, Type::Scalar(_)) || matches!(target, Type::Scalar(_)) {
        super::discovery::validate_cast(source, target)?;
        return match (value, target) {
            (Value::Null, _) => Ok(Value::Null),
            (Value::Text(s), Type::Scalar(k)) => k.parse_with_context(&s, -1, context),
            (v, _) if source == target => Ok(v),
            (Value::Scalar(super::discovery::Kind::Xid8, s), super::txid::XID) => {
                Ok(Value::Scalar(
                    super::discovery::Kind::Xid,
                    (super::txid::number(&s)? as u32).to_string(),
                ))
            }
            (Value::Scalar(_, text), Type::Scalar(target)) if source.is_mac() => {
                super::mac::convert(&text, target)
            }
            (Value::Tid(b, o), _) => cast_context(
                Value::Text(format!("({b},{o})")),
                Type::Text,
                target,
                explicit,
                context,
            ),
            (Value::Scalar(_, text), Type::Array(element)) => {
                let values = super::discovery::vector_values(&text)?;
                let dimensions = if values.is_empty() {
                    vec![]
                } else {
                    vec![super::array::Dimension {
                        lower: 0,
                        length: values.len(),
                    }]
                };
                let result = super::array::Array {
                    element,
                    dimensions,
                    values,
                };
                if !super::array::valid(&result, element) {
                    return Err(SqlError::new(
                        "54000",
                        "catalog vector exceeds array bounds",
                    ));
                }
                Ok(Value::Array(Box::new(result)))
            }
            (v @ Value::Scalar(k, _), _) => {
                let mut text = v.wire_with_context(context).unwrap();
                if k == super::discovery::Kind::Bpchar {
                    text.truncate(text.trim_end_matches(' ').len());
                }
                cast_context(Value::Text(text), Type::Text, target, explicit, context)
            }
            _ => Err(SqlError::new("XX000", "invalid scalar conversion")),
        };
    }
    if matches!(source, Type::Timestamptz(_)) || matches!(target, Type::Timestamptz(_)) {
        return cast_timestamptz(value, source, target, explicit, context);
    }
    if matches!(
        source,
        Type::Int4Range | Type::Range(_) | Type::MultiRange(_) | Type::AnyRange
    ) || matches!(
        target,
        Type::Int4Range | Type::Range(_) | Type::MultiRange(_) | Type::AnyRange
    ) {
        return super::int4range::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Base(_)) || matches!(target, Type::Base(_)) {
        return super::base::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Enum(_) | Type::AnyEnum)
        || matches!(target, Type::Enum(_) | Type::AnyEnum)
    {
        return super::enums::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Hstore(_)) || matches!(target, Type::Hstore(_)) {
        return super::hstore_cast::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Vector(_)) || matches!(target, Type::Vector(_)) {
        return super::vector_cast::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Halfvec(_)) || matches!(target, Type::Halfvec(_)) {
        return super::halfvec_cast::cast(value, source, target, explicit, context);
    }
    if source.is_bits() || target.is_bits() {
        return super::bits::cast(value, source, target, explicit, context);
    }
    if target == Type::TxidSnapshot || source == Type::TxidSnapshot {
        return match (value, target) {
            (Value::Null, _) => Ok(Value::Null),
            (Value::Text(s), Type::TxidSnapshot) => super::txid::input(&s).map(Value::Text),
            (Value::Text(s), Type::Text) => Ok(Value::Text(s)),
            _ => Err(SqlError::new(
                "42846",
                "unsupported transaction snapshot cast",
            )),
        };
    }
    if source == Type::PgLsn || target == Type::PgLsn {
        return super::lsn::cast(value, source, target, explicit, context);
    }
    if source == Type::Uuid || target == Type::Uuid {
        return super::uuid::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::TsVector | Type::TsQuery)
        || matches!(target, Type::TsVector | Type::TsQuery)
    {
        return super::tsvector::cast(value, source, target, explicit, context);
    }
    if source.is_numeric() || target.is_numeric() {
        return super::numeric::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Registered(_)) || matches!(target, Type::Registered(_)) {
        return super::reg_alias::cast(value, target, context);
    }
    if matches!(source, Type::Regtype | Type::Regnamespace)
        || matches!(target, Type::Regtype | Type::Regnamespace)
    {
        return super::regtype::cast(value, source, target, explicit, context);
    }
    if source == Type::Regclass || target == Type::Regclass {
        return super::regclass::cast(value, source, target, explicit, context);
    }
    if matches!(source, Type::Array(_) | Type::AnyArray)
        || matches!(target, Type::Array(_) | Type::AnyArray)
    {
        return super::array_cast::cast(value, source, target, explicit, context);
    }
    if source == Type::Jsonb || target == Type::Jsonb {
        return super::jsonb_cast::cast(value, source, target, explicit, context);
    }
    if let Type::Varchar(length) = target {
        let value = cast_context(value, source.string_cast_type(), Type::Text, false, context)?;
        return match value {
            Value::Null => Ok(Value::Null),
            Value::Text(text) => Ok(Value::Text(super::varchar::input(text, length, explicit)?)),
            _ => Err(SqlError::new("XX000", "invalid varchar conversion")),
        };
    }
    let source = source.string_cast_type();
    validate_timestamp_cast(source, target)?;
    super::date::validate_cast(source, target)?;
    super::inet::validate_cast(source, target)?;
    super::json::validate_cast(source, target)?;
    super::float8::validate_cast(source, target)?;
    super::bytea::validate_cast(source, target)?;
    super::integer::validate_cast(source, target)?;
    super::cstring::validate_cast(source, target)?;
    super::oid::validate_cast(source, target)?;
    super::char_type::validate_cast(source, target)?;
    super::regproc::validate_cast(source, target)?;
    if value == Value::Null {
        return Ok(value);
    }
    let result = match (value, target) {
        (Value::Text(value), Type::Inet) => Value::Inet(super::inet::input(&value)?),
        (Value::Inet(value), Type::Text) => Value::Text(value.output(true)),
        (Value::Text(value), Type::Json) => {
            super::json::validate(&value)?;
            Value::Json(value)
        }
        (Value::Json(value), Type::Text) => Value::Text(value),
        (Value::Text(value), Type::Date) => {
            Value::Date(super::date::input_with_context(&value, context)?)
        }
        (Value::Date(value), Type::Text) => {
            Value::Text(super::date::output(value, context.date_style))
        }
        (Value::Date(value), Type::Timestamp(_)) => {
            Value::Timestamp(super::date::to_timestamp(value)?)
        }
        (Value::Timestamp(value), Type::Date) => Value::Date(super::date::from_timestamp(value)),
        (Value::Integer(value), Type::Bytea) => {
            Value::Bytes(value.to_be_bytes()[8 - source.size() as usize..].to_vec())
        }
        (Value::Bytes(value), Type::Int2 | Type::Int4 | Type::Int8) => {
            Value::Integer(super::bytea::integer(&value, target)?)
        }
        (Value::Text(value), Type::Bytea) => Value::Bytes(super::bytea::input(&value)?),
        (Value::Bytes(value), Type::Text) => {
            Value::Text(super::bytea::output(&value, context.bytea_escape))
        }
        (Value::Text(value), Type::Float4) => Value::Float4(super::float4::input(&value)?),
        (Value::Integer(value), Type::Float4) => {
            Value::Float4(super::float4::Float4::new(value as f32))
        }
        (Value::Float4(value), Type::Float8) => {
            Value::Float8(super::float8::Float8::new(f64::from(value.get())))
        }
        (Value::Float8(value), Type::Float4) => Value::Float4(super::float4::narrow(value.get())?),
        (Value::Float4(value), Type::Int2 | Type::Int4 | Type::Int8) => Value::Integer(
            super::float8::integer(super::float8::Float8::new(f64::from(value.get())), target)?,
        ),
        (Value::Float4(value), Type::Text) => {
            Value::Text(super::float4::render(value, context.extra_float_digits))
        }
        (Value::Text(value), Type::Float8) => Value::Float8(super::float8::input(&value)?),
        (Value::Integer(value), Type::Float8) => {
            Value::Float8(super::float8::Float8::new(value as f64))
        }
        (Value::Float8(value), Type::Int2 | Type::Int4 | Type::Int8) => {
            Value::Integer(super::float8::integer(value, target)?)
        }
        (Value::Float8(value), Type::Text) => {
            Value::Text(super::float8::render(value, context.extra_float_digits))
        }
        (Value::Text(value), Type::Timestamp(precision)) => {
            Value::Timestamp(super::timestamp::round(
                super::timestamp::input_with_context(&value, context)?,
                precision,
            )?)
        }
        (Value::Timestamp(value), Type::Timestamp(precision)) => {
            Value::Timestamp(super::timestamp::round(value, precision)?)
        }
        (Value::Timestamp(value), Type::Text) => {
            Value::Text(super::timestamp::output(value, context.date_style))
        }
        (Value::Text(value), Type::Cstring) => Value::Text(value),
        (Value::Text(value), Type::Text) if source == Type::Cstring => Value::Text(value),
        (Value::Text(value), Type::Regproc) => {
            Value::Procedure(super::regproc::input_with_context(&value, context)?)
        }
        (Value::Integer(value), Type::Regproc) => {
            Value::Procedure(if matches!(source, Type::Int2 | Type::Int4) {
                value as i32 as u32
            } else {
                u32::try_from(value).map_err(|_| SqlError::new("22003", "OID out of range"))?
            })
        }
        (Value::Procedure(value), Type::Int4) => Value::Integer(value as i32 as i64),
        (Value::Procedure(value), Type::Int8 | Type::Oid) => Value::Integer(value as i64),
        (Value::Procedure(value), Type::Text) => {
            Value::Text(super::regproc::output_with_context(value, context))
        }
        (Value::Text(value), Type::Char) => Value::Byte(super::char_type::input(&value)),
        (Value::Integer(value), Type::Char) => Value::Byte(
            i8::try_from(value).map_err(|_| SqlError::new("22003", "\"char\" out of range"))? as u8,
        ),
        (Value::Byte(value), Type::Int4) => Value::Integer(value as i8 as i64),
        (Value::Byte(value), Type::Text) => Value::Text(super::char_type::output(value)),
        (value, Type::Name) => {
            let mut text = match value {
                Value::RawText(b) => super::encoding::convert(&b, "UTF8")?,
                Value::Tid(b, o) => format!("({b},{o})"),
                Value::Array(value) => super::array::output(&value, context),
                Value::Inet(value) => value.output(false),
                Value::Jsonb(value) => super::jsonb::output(&value),
                Value::Date(value) => super::date::output(value, context.date_style),
                Value::Bytes(value) => super::bytea::output(&value, context.bytea_escape),
                Value::Scalar(_, text)
                | Value::Bits(text)
                | Value::Text(text)
                | Value::Json(text) => text,
                Value::Bool(value) => if value { "t" } else { "f" }.into(),
                Value::Integer(value) => value.to_string(),
                Value::Float4(value) => super::float4::render(value, context.extra_float_digits),
                Value::Float8(value) => super::float8::render(value, context.extra_float_digits),
                Value::Numeric(value) => value.output(),
                Value::TsVector(value) => value.output(),
                Value::TsQuery(value) => value.output(),
                Value::PgLsn(value) => super::lsn::output(value),
                Value::Uuid(value) => value.output(),
                Value::Halfvec(value) => value.output(),
                Value::Vector(value) => value.output(),
                Value::Enum(value) => value.label,
                Value::Hstore(_, value) => value.output(),
                Value::Int4Range(value) => value.output(),
                Value::Int4MultiRange(value) => value.output(),
                Value::Range(v) => v.output(context),
                Value::MultiRange(parts) => super::ranges::multirange::output(&parts, context),
                Value::Byte(value) => super::char_type::output(value),
                Value::Procedure(value) => super::regproc::output_with_context(value, context),
                Value::Registered(k, v) => k.output(v, context),
                Value::Namespace(value) => super::regtype::namespace_output(value, context),
                Value::TypeOid(value) => super::regtype::output(value, context),
                Value::Relation(value) => super::regclass::output_with_context(value, context),
                Value::Timestamp(value) => super::timestamp::output(value, context.date_style),
                Value::Timetz(value) => value.output(),
                Value::Timestamptz(value) => {
                    super::timestamptz::output(value, context.timezone, context.date_style)
                }
                Value::GeneratedExpression(pair) => pair.0,
                Value::Record(record) => record.output(context),
                Value::Null => unreachable!(),
            };
            let mut end = text.len().min(63);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            Value::Text(text)
        }
        (Value::Record(v), Type::Text) => Value::Text(v.output(context)),
        (Value::Text(text), Type::Text) if source == Type::Name => Value::Text(text),
        (Value::Text(s), Type::Oid) => Value::Integer(super::oid::parse(&s)? as i64),
        (Value::Integer(i), Type::Oid) => {
            Value::Integer(if matches!(source, Type::Int2 | Type::Int4) {
                (i as i32 as u32) as i64
            } else {
                u32::try_from(i).map_err(|_| SqlError::new("22003", "OID out of range"))? as i64
            })
        }
        (Value::Integer(i), Type::Int4) if source == Type::Oid => {
            Value::Integer(i as u32 as i32 as i64)
        }
        (Value::Integer(i), Type::Int8) if source == Type::Oid => Value::Integer(i),
        (Value::Text(s), Type::Bool) => Value::Bool(boolean(&s)?),
        (Value::Integer(i), Type::Bool) => Value::Bool(i != 0),
        (Value::Bool(b), Type::Text) => Value::Text(b.to_string()),
        (Value::Integer(i), Type::Text) => Value::Text(i.to_string()),
        (Value::Bool(b), Type::Int4 | Type::Int8) => Value::Integer(i64::from(b)),
        (Value::Text(s), Type::Int2 | Type::Int4 | Type::Int8) => {
            Value::Integer(super::integer::input(&s, target)?)
        }
        (v, t)
            if source == t
                || source == Type::Unknown
                || matches!(
                    (source, t),
                    (
                        Type::Int2 | Type::Int4 | Type::Int8,
                        Type::Int2 | Type::Int4 | Type::Int8
                    )
                ) =>
        {
            v
        }
        _ => {
            return Err(SqlError::new(
                "42846",
                format!("cannot cast type {} to {}", source.name(), target.name()),
            ));
        }
    };
    if target == Type::Int2 {
        if let Value::Integer(i) = result {
            i16::try_from(i).map_err(|_| SqlError::new("22003", "smallint out of range"))?;
        }
    }
    if target == Type::Int4 {
        if let Value::Integer(i) = result {
            i32::try_from(i).map_err(|_| SqlError::new("22003", "integer out of range"))?;
        }
    }
    Ok(result)
}

pub fn validate_timestamp_cast(source: Type, target: Type) -> Result<()> {
    if matches!(source, Type::Timestamp(_))
        && target.base_type() == Type::Scalar(super::discovery::Kind::Time)
    {
        return Ok(());
    }
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if matches!(source, Type::Timestamptz(_))
        && matches!(
            target,
            Type::Scalar(super::discovery::Kind::Time) | Type::Timetz(_)
        )
    {
        return Ok(());
    }
    if !matches!(source, Type::Timestamp(_) | Type::Timestamptz(_))
        && !matches!(target, Type::Timestamp(_) | Type::Timestamptz(_))
    {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Timestamp(_) | Type::Timestamptz(_),
            Type::Timestamp(_) | Type::Timestamptz(_) | Type::Text | Type::Name | Type::Date
        ) | (
            Type::Unknown | Type::Text | Type::Name | Type::Date,
            Type::Timestamp(_) | Type::Timestamptz(_)
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn is_timezone_comparison(left: Type, right: Type) -> bool {
    matches!(
        (left, right),
        (Type::Timestamp(_) | Type::Date, Type::Timestamptz(_))
            | (Type::Timestamptz(_), Type::Timestamp(_) | Type::Date)
    )
}

pub fn compare_values(
    left: &Value,
    left_type: Type,
    right: &Value,
    right_type: Type,
    context: EvaluationContext,
) -> Result<Option<std::cmp::Ordering>> {
    if left == &Value::Null || right == &Value::Null {
        return Ok(None);
    }
    if left_type == right_type
        && matches!(
            left_type,
            super::money::TYPE
                | super::txid::XID8
                | super::clock_types::INTERVAL
                | Type::Scalar(super::discovery::Kind::Cidr)
        )
    {
        return Ok(Some(super::order::compare(left, right)));
    }
    if let (
        Value::Scalar(super::discovery::Kind::Path, a),
        Value::Scalar(super::discovery::Kind::Path, b),
    ) = (left, right)
    {
        // PostgreSQL compares paths by vertex count. Canonical paths have 2n-1 commas.
        return Ok(Some(a.matches(',').count().cmp(&b.matches(',').count())));
    }
    if let (
        Value::Scalar(super::discovery::Kind::OidVector, a),
        Value::Scalar(super::discovery::Kind::OidVector, b),
    ) = (left, right)
    {
        return Ok(Some(super::discovery::oid_vector_order(a, b)));
    }
    if let (
        Value::Scalar(super::discovery::Kind::Bpchar, a),
        Value::Scalar(super::discovery::Kind::Bpchar, b),
    ) = (left, right)
    {
        return Ok(Some(a.trim_end_matches(' ').cmp(b.trim_end_matches(' '))));
    }
    if matches!(
        (left_type, right_type),
        (Type::Float4, Type::Float8) | (Type::Float8, Type::Float4)
    ) {
        let left = cast_context(left.clone(), left_type, Type::Float8, false, context)?;
        let right = cast_context(right.clone(), right_type, Type::Float8, false, context)?;
        return Ok(Some(left.cmp(&right)));
    }
    if mixed_datetime(left_type, right_type) {
        // Compare in a wider domain than the cast target. Finite dates can
        // exceed timestamp's upper bound, and offsets can cross either end.
        let zoned = is_timezone_comparison(left_type, right_type);
        let a = temporal_key(left, zoned, context)?;
        let b = temporal_key(right, zoned, context)?;
        Ok(Some(a.cmp(&b)))
    } else {
        Ok(Some(left.cmp(right)))
    }
}

pub(super) fn mixed_datetime(left: Type, right: Type) -> bool {
    is_timezone_comparison(left, right)
        || matches!(
            (left, right),
            (Type::Date, Type::Timestamp(_)) | (Type::Timestamp(_), Type::Date)
        )
}

fn temporal_key(value: &Value, zoned: bool, context: EvaluationContext) -> Result<i128> {
    let local = match value {
        Value::Date(i32::MIN) | Value::Timestamp(i64::MIN) | Value::Timestamptz(i64::MIN) => {
            return Ok(i128::MIN);
        }
        Value::Date(i32::MAX) | Value::Timestamp(i64::MAX) | Value::Timestamptz(i64::MAX) => {
            return Ok(i128::MAX);
        }
        Value::Date(days) => i128::from(*days) * 86_400_000_000,
        Value::Timestamp(v) => i128::from(*v),
        Value::Timestamptz(v) => return Ok(i128::from(*v)),
        _ => return Err(SqlError::new("XX000", "expected a date or timestamp")),
    };
    if !zoned || local >= i128::from(super::timestamp::END_TIMESTAMP) {
        return Ok(local);
    }
    match context.timezone.local_to_utc(local as i64) {
        Ok(v) => Ok(i128::from(v)),
        Err(err) if err.code == "22008" && local > 0 => Ok(i128::MAX - 1),
        Err(err) => Err(err),
    }
}

fn cast_timestamptz(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_timestamp_cast(source, target)?;
    if value == Value::Null {
        return Ok(Value::Null);
    }
    match (value, target) {
        (Value::Text(text), Type::Timestamptz(precision)) => {
            Ok(Value::Timestamptz(super::timestamptz::round(
                super::timestamptz::input_with_context(&text, context)?,
                precision,
            )?))
        }
        (Value::Timestamptz(value), Type::Timestamptz(precision)) => Ok(Value::Timestamptz(
            super::timestamptz::round(value, precision)?,
        )),
        (Value::Timestamp(value), Type::Timestamptz(precision)) => {
            Ok(Value::Timestamptz(super::timestamptz::round(
                super::timestamptz::from_timestamp(value, context.timezone)?,
                precision,
            )?))
        }
        (Value::Date(value), Type::Timestamptz(precision)) => {
            Ok(Value::Timestamptz(super::timestamptz::round(
                super::timestamptz::from_timestamp(
                    super::date::to_timestamp(value)?,
                    context.timezone,
                )
                .map_err(|error| {
                    if error.code == "22008" {
                        SqlError::new("22008", "date out of range for timestamp")
                    } else {
                        error
                    }
                })?,
                precision,
            )?))
        }
        (Value::Timestamptz(value), Type::Timestamp(precision)) => {
            Ok(Value::Timestamp(super::timestamp::round(
                super::timestamptz::to_timestamp(value, context.timezone)?,
                precision,
            )?))
        }
        (Value::Timestamptz(value), Type::Date) => Ok(Value::Date(super::date::from_timestamp(
            super::timestamptz::to_timestamp(value, context.timezone)?,
        ))),
        (Value::Timestamptz(value), Type::Text | Type::Name | Type::Varchar(_)) => cast_context(
            Value::Text(super::timestamptz::output(
                value,
                context.timezone,
                context.date_style,
            )),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid timestamptz cast value")),
    }
}
