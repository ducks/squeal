#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Function {
    FormatType = 1081,
    ShobjDescription = 1993,
    ObjDescription = 1215,
    IndexAmProperty = 636,
    IndexProperty = 637,
    IndexColumnProperty = 638,
    PgGetIndexdef = 1643,
    PgGetRuledef = 2504,
    PgGetTriggerdef = 1662,
    PgGetConstraintdef = 1387,
    ColDescription = 1216,
    PgGetExpr = 1716,
    Now = 1299,
    Pi = 1610,
    Random = 1598,
    RandomNormal = 6212,
    SetSeed = 1599,
    TableIsVisible = 2079,
    TypeIsVisible = 2080,
    RoutineIsVisible = 2081,
    RoutineArguments = 2162,
    RoutineResult = 2165,
    RoutineDefinition = 2098,
    Publishable = 6121,
    ArrayDims = 747,
    Cardinality = 3179,
    ArrayLower = 2091,
    ArrayUpper = 2092,
    CurrentSchemas = 1403,
    NumaAvailable = 4099,
    ShmemAllocationsNuma = 4100,
    Version = 89,
    UnicodeVersion = 4549,
    UnicodeAssigned = 6105,
    Normalize = 4350,
    IsNormalized = 4351,
    SchemaPrivilege = 2268,
    Notify = 3036,
    QueueUsage = 3296,
    DatabaseEncoding = 1039,
    ConvertFrom = 1714,
    ConvertTo = 1717,
    Convert = 1813,
    EncodingName = 1597,
    Initcap = 872,
    Casefold = 6412,
    Position = 849,
    Ascii = 1620,
    UniStr = 6198,
    Translate = 878,
    Lpad = 873,
    Rpad = 874,
    StrPos = 868,
    SplitPart = 2088,
    OctetLength = 1374,
    BitLength = 1811,
    CharLength = 1381,
    Length = 1317,
    ParseIdent = 1268,
    ArrayToString = 395,
    ArrayLength = 2176,
    AmValidate = 338,
    UserById = 1642,
    Repeat = 1622,
    Format = 3539,
    ToChar = 1773,
    ToNumber = 1777,
    Masklen = 697,
    Abs = 1397,
    Floor = 2309,
    ColumnCompression = 2121,
    SizePretty = 2288,
    SizeBytes = 3334,
    ToBin = 6330,
    ToBin64 = 6331,
    ToOct = 6332,
    ToOct64 = 6333,
    ToHex = 2089,
    ToHex64 = 2090,
    RelationSize = 2325,
    RelationFilenode = 2999,
    FilenodeRelation = 3454,
    Gcd = 5044,
    Lcm = 5046,
    Lower = 870,
    Upper = 871,
    Md5 = 2311,
    Sha256 = 3420,
    Sha224 = 3419,
    Sha384 = 3421,
    Sha512 = 3422,
    Crc32 = 6364,
    Crc32c = 6365,
    GetByte = 721,
    SetByte = 722,
    GetBit = 723,
    SetBit = 724,
    BitCount = 6163,
    Encode = 1946,
    Decode = 1947,
    Substr = 877,
    Overlay = 1405,
    TextLeft = 3060,
    TextRight = 3061,
    Reverse = 3062,
    BothTrim = 885,
    LeftTrim = 881,
    RightTrim = 882,
    QuoteIdent = 1282,
    QuoteLiteral = 1283,
    Concat = 3058,
    ConcatWs = 3059,
    ToDate = 1780,
    Replace = 2087,
    LikeEscape = 1637,
    Chr = 1621,
    RegexpMatch = 3396,
    RegexpSplitToArray = 2767,
    RegexpCount = 6254,
    RegexpInstr = 6257,
    RegexpLike = 6263,
    RegexpSubstr = 6265,
    RegexpReplace = 2285,
    ArrayPosition = 3277,
    GenRandomUuid = 3432,
    UuidV4 = 6428,
    UuidV7 = 6429,
    UuidExtractTimestamp = 6342,
    UuidExtractVersion = 6343,
    NumericIn = 1701,
    SetWeight = 3624,
    TsRankCd = 3709,
    ToTsQuery = 3746,
    PhraseToTsQuery = 5006,
    TsLexize = 3723,
    ToTsVector = 3745,
    TsVectorIn = 3610,
    TsQueryIn = 3612,
    TxidSnapshotIn = 2939,
    PgLsnIn = 3229,
    UuidIn = 2952,
    ArrayIn = 750,
    RangeIn = 3834,
    AnyRangeIn = 3832,
    EnumIn = 3506,
    EnumFirst = 3528,
    EnumLast = 3529,
    EnumRange = 3531,
    DomainIn = 2597,
    AnyIn = 2294,
    AnyElementIn = 2312,
    AnyEnumIn = 3504,
    AnyArrayIn = 2296,
    BoolIn = 1242,
    ByteaIn = 1244,
    CharIn = 1245,
    NameIn = 34,
    Int2In = 38,
    Int4In = 42,
    RegprocIn = 44,
    RegclassIn = 2218,
    StatisticsColumns = 6174,
    RegprocedureIn = 2212,
    RegoperIn = 2214,
    RegoperatorIn = 2216,
    RegconfigIn = 3736,
    RegdictionaryIn = 3771,
    RegroleIn = 4098,
    RegcollationIn = 4193,
    RegnamespaceIn = 4084,
    RegtypeIn = 2220,
    AclitemIn = 1031,
    TextIn = 46,
    Int8In = 460,
    Float4In = 200,
    Float8In = 214,
    OidIn = 1798,
    CstringIn = 2292,
    Int2VectorIn = 40,
    OidVectorIn = 54,
    XmlIn = 2893,
    Point = 1440,
    Lseg = 993,
    Line = 1493,
    LineEq = 1492,
    PointIn = 117,
    LsegIn = 119,
    PathIn = 121,
    IsClosed = 1430,
    IsOpen = 1431,
    PClose = 1433,
    POpen = 1434,
    BoxIn = 123,
    PolygonIn = 347,
    LineIn = 1490,
    CidrIn = 1267,
    CircleArea = 1468,
    Diameter = 1469,
    Radius = 1470,
    Center = 1543,
    CircleCenter = 1472,
    CircleDistance = 1471,
    CircleEq = 1462,
    CircleNe = 1463,
    CircleLt = 1464,
    CircleGt = 1465,
    CircleLe = 1466,
    CircleGe = 1467,
    CircleIn = 1450,
    CashLarger = 898,
    CashSmaller = 899,
    CashWords = 935,
    MoneyIn = 886,
    TidIn = 48,
    CidIn = 52,
    XidIn = 50,
    Xid8In = 5070,
    PgSnapshotIn = 5055,
    TidOut = 49,
    Float4Send = 2425,
    TidSend = 2439,
    CurrTid = 1294,
    TidEq = 1292,
    TidNe = 1265,
    TidGt = 2790,
    TidLt = 2791,
    TidGe = 2792,
    TidLe = 2793,
    BtTidCmp = 2794,
    TidLarger = 2795,
    TidSmaller = 2796,
    MacaddrIn = 436,
    Macaddr8In = 4110,
    DescribeObject = 3537,
    MacTrunc = 753,
    MacSet7 = 4125,
    MacNot = 3144,
    Mac8Not = 4120,
    BpcharIn = 1044,
    TimeIn = 1143,
    TimetzIn = 1350,
    IntervalIn = 1160,
    BitIn = 1564,
    VarbitIn = 1579,
    VarcharIn = 1046,
    TimestampIn = 1312,
    TimestamptzIn = 1150,
    DateIn = 1084,
    InetIn = 910,
    RowToJson = 3155,
    JsonIn = 321,
    JsonbIn = 3806,
    JsonPathIn = 4001,
    BoolEq = 60,
    BoolNe = 84,
    InputIsValid = 6210,
    InputErrorInfo = 6211,
    PartitionTree = 3423,
    PartitionRoot = 3424,
    PartitionKeyDef = 3352,
    PartitionConstraintDef = 3408,
    PartitionAncestors = 3425,
}

// Only executable functions belong here. PostgreSQL's pg_proc.dat supplies
// stable identities, not permission to advertise unimplemented functions.
const FUNCTIONS: &[(&str, Function)] = &[
    ("format_type", Function::FormatType),
    ("shobj_description", Function::ShobjDescription),
    ("obj_description", Function::ObjDescription),
    ("pg_indexam_has_property", Function::IndexAmProperty),
    ("pg_index_has_property", Function::IndexProperty),
    (
        "pg_index_column_has_property",
        Function::IndexColumnProperty,
    ),
    ("pg_get_indexdef", Function::PgGetIndexdef),
    ("pg_get_ruledef", Function::PgGetRuledef),
    ("pg_get_triggerdef", Function::PgGetTriggerdef),
    ("pg_get_constraintdef", Function::PgGetConstraintdef),
    ("col_description", Function::ColDescription),
    ("pg_get_expr", Function::PgGetExpr),
    ("now", Function::Now),
    ("pi", Function::Pi),
    ("random", Function::Random),
    ("random_normal", Function::RandomNormal),
    ("setseed", Function::SetSeed),
    ("pg_table_is_visible", Function::TableIsVisible),
    ("pg_type_is_visible", Function::TypeIsVisible),
    ("pg_function_is_visible", Function::RoutineIsVisible),
    ("pg_get_function_arguments", Function::RoutineArguments),
    ("pg_get_function_result", Function::RoutineResult),
    ("pg_get_functiondef", Function::RoutineDefinition),
    ("pg_relation_is_publishable", Function::Publishable),
    ("array_dims", Function::ArrayDims),
    ("cardinality", Function::Cardinality),
    ("array_lower", Function::ArrayLower),
    ("array_upper", Function::ArrayUpper),
    ("current_schemas", Function::CurrentSchemas),
    ("pg_numa_available", Function::NumaAvailable),
    (
        "pg_get_shmem_allocations_numa",
        Function::ShmemAllocationsNuma,
    ),
    ("version", Function::Version),
    ("unicode_version", Function::UnicodeVersion),
    ("unicode_assigned", Function::UnicodeAssigned),
    ("normalize", Function::Normalize),
    ("is_normalized", Function::IsNormalized),
    ("has_schema_privilege", Function::SchemaPrivilege),
    ("pg_notify", Function::Notify),
    ("pg_notification_queue_usage", Function::QueueUsage),
    ("getdatabaseencoding", Function::DatabaseEncoding),
    ("convert_from", Function::ConvertFrom),
    ("convert_to", Function::ConvertTo),
    ("convert", Function::Convert),
    ("pg_encoding_to_char", Function::EncodingName),
    ("initcap", Function::Initcap),
    ("casefold", Function::Casefold),
    ("position", Function::Position),
    ("ascii", Function::Ascii),
    ("unistr", Function::UniStr),
    ("translate", Function::Translate),
    ("lpad", Function::Lpad),
    ("rpad", Function::Rpad),
    ("strpos", Function::StrPos),
    ("split_part", Function::SplitPart),
    ("char_length", Function::CharLength),
    ("octet_length", Function::OctetLength),
    ("bit_length", Function::BitLength),
    ("length", Function::Length),
    ("parse_ident", Function::ParseIdent),
    ("array_to_string", Function::ArrayToString),
    ("array_length", Function::ArrayLength),
    ("amvalidate", Function::AmValidate),
    ("pg_get_userbyid", Function::UserById),
    ("pg_describe_object", Function::DescribeObject),
    ("repeat", Function::Repeat),
    ("format", Function::Format),
    ("to_char", Function::ToChar),
    ("to_number", Function::ToNumber),
    ("masklen", Function::Masklen),
    ("abs", Function::Abs),
    ("floor", Function::Floor),
    ("pg_column_compression", Function::ColumnCompression),
    ("pg_size_pretty", Function::SizePretty),
    ("pg_size_bytes", Function::SizeBytes),
    ("to_bin", Function::ToBin),
    ("to_oct", Function::ToOct),
    ("to_hex", Function::ToHex),
    ("pg_relation_size", Function::RelationSize),
    ("pg_relation_filenode", Function::RelationFilenode),
    ("pg_filenode_relation", Function::FilenodeRelation),
    ("gcd", Function::Gcd),
    ("lcm", Function::Lcm),
    ("lower", Function::Lower),
    ("upper", Function::Upper),
    ("md5", Function::Md5),
    ("sha256", Function::Sha256),
    ("sha224", Function::Sha224),
    ("sha384", Function::Sha384),
    ("sha512", Function::Sha512),
    ("crc32", Function::Crc32),
    ("crc32c", Function::Crc32c),
    ("get_byte", Function::GetByte),
    ("set_byte", Function::SetByte),
    ("get_bit", Function::GetBit),
    ("set_bit", Function::SetBit),
    ("bit_count", Function::BitCount),
    ("encode", Function::Encode),
    ("decode", Function::Decode),
    ("substr", Function::Substr),
    ("overlay", Function::Overlay),
    ("left", Function::TextLeft),
    ("right", Function::TextRight),
    ("reverse", Function::Reverse),
    ("btrim", Function::BothTrim),
    ("ltrim", Function::LeftTrim),
    ("rtrim", Function::RightTrim),
    ("quote_ident", Function::QuoteIdent),
    ("quote_literal", Function::QuoteLiteral),
    ("concat", Function::Concat),
    ("concat_ws", Function::ConcatWs),
    ("to_date", Function::ToDate),
    ("replace", Function::Replace),
    ("like_escape", Function::LikeEscape),
    ("chr", Function::Chr),
    ("regexp_match", Function::RegexpMatch),
    ("regexp_split_to_array", Function::RegexpSplitToArray),
    ("regexp_count", Function::RegexpCount),
    ("regexp_instr", Function::RegexpInstr),
    ("regexp_like", Function::RegexpLike),
    ("regexp_substr", Function::RegexpSubstr),
    ("regexp_replace", Function::RegexpReplace),
    ("array_position", Function::ArrayPosition),
    ("gen_random_uuid", Function::GenRandomUuid),
    ("uuidv4", Function::UuidV4),
    ("uuidv7", Function::UuidV7),
    ("uuid_extract_timestamp", Function::UuidExtractTimestamp),
    ("uuid_extract_version", Function::UuidExtractVersion),
    ("numeric_in", Function::NumericIn),
    ("setweight", Function::SetWeight),
    ("to_tsquery", Function::ToTsQuery),
    ("phraseto_tsquery", Function::PhraseToTsQuery),
    ("ts_rank_cd", Function::TsRankCd),
    ("ts_lexize", Function::TsLexize),
    ("to_tsvector", Function::ToTsVector),
    ("tsvectorin", Function::TsVectorIn),
    ("tsqueryin", Function::TsQueryIn),
    ("txid_snapshot_in", Function::TxidSnapshotIn),
    ("pg_lsn_in", Function::PgLsnIn),
    ("uuid_in", Function::UuidIn),
    ("array_in", Function::ArrayIn),
    ("range_in", Function::RangeIn),
    ("anyrange_in", Function::AnyRangeIn),
    ("enum_in", Function::EnumIn),
    ("enum_first", Function::EnumFirst),
    ("enum_last", Function::EnumLast),
    ("enum_range", Function::EnumRange),
    ("domain_in", Function::DomainIn),
    ("any_in", Function::AnyIn),
    ("anyelement_in", Function::AnyElementIn),
    ("anyenum_in", Function::AnyEnumIn),
    ("anyarray_in", Function::AnyArrayIn),
    ("boolin", Function::BoolIn),
    ("byteain", Function::ByteaIn),
    ("charin", Function::CharIn),
    ("namein", Function::NameIn),
    ("int2in", Function::Int2In),
    ("int4in", Function::Int4In),
    ("regprocin", Function::RegprocIn),
    ("regclassin", Function::RegclassIn),
    (
        "pg_get_statisticsobjdef_columns",
        Function::StatisticsColumns,
    ),
    ("regprocedurein", Function::RegprocedureIn),
    ("regoperin", Function::RegoperIn),
    ("regoperatorin", Function::RegoperatorIn),
    ("regconfigin", Function::RegconfigIn),
    ("regdictionaryin", Function::RegdictionaryIn),
    ("regrolein", Function::RegroleIn),
    ("regcollationin", Function::RegcollationIn),
    ("regnamespacein", Function::RegnamespaceIn),
    ("regtypein", Function::RegtypeIn),
    ("aclitemin", Function::AclitemIn),
    ("textin", Function::TextIn),
    ("int8in", Function::Int8In),
    ("float4in", Function::Float4In),
    ("float8in", Function::Float8In),
    ("oidin", Function::OidIn),
    ("cstring_in", Function::CstringIn),
    ("int2vectorin", Function::Int2VectorIn),
    ("oidvectorin", Function::OidVectorIn),
    ("xml_in", Function::XmlIn),
    ("point", Function::Point),
    ("lseg", Function::Lseg),
    ("line", Function::Line),
    ("line_eq", Function::LineEq),
    ("point_in", Function::PointIn),
    ("lseg_in", Function::LsegIn),
    ("path_in", Function::PathIn),
    ("isclosed", Function::IsClosed),
    ("isopen", Function::IsOpen),
    ("pclose", Function::PClose),
    ("popen", Function::POpen),
    ("box_in", Function::BoxIn),
    ("poly_in", Function::PolygonIn),
    ("line_in", Function::LineIn),
    ("cidr_in", Function::CidrIn),
    ("area", Function::CircleArea),
    ("diameter", Function::Diameter),
    ("radius", Function::Radius),
    ("center", Function::Center),
    ("circle_center", Function::CircleCenter),
    ("circle_distance", Function::CircleDistance),
    ("circle_eq", Function::CircleEq),
    ("circle_ne", Function::CircleNe),
    ("circle_lt", Function::CircleLt),
    ("circle_gt", Function::CircleGt),
    ("circle_le", Function::CircleLe),
    ("circle_ge", Function::CircleGe),
    ("circle_in", Function::CircleIn),
    ("cashlarger", Function::CashLarger),
    ("cashsmaller", Function::CashSmaller),
    ("cash_words", Function::CashWords),
    ("cash_in", Function::MoneyIn),
    ("tidin", Function::TidIn),
    ("cidin", Function::CidIn),
    ("xidin", Function::XidIn),
    ("xid8in", Function::Xid8In),
    ("pg_snapshot_in", Function::PgSnapshotIn),
    ("tidout", Function::TidOut),
    ("float4send", Function::Float4Send),
    ("tidsend", Function::TidSend),
    ("currtid2", Function::CurrTid),
    ("tideq", Function::TidEq),
    ("tidne", Function::TidNe),
    ("tidgt", Function::TidGt),
    ("tidlt", Function::TidLt),
    ("tidge", Function::TidGe),
    ("tidle", Function::TidLe),
    ("bttidcmp", Function::BtTidCmp),
    ("tidlarger", Function::TidLarger),
    ("tidsmaller", Function::TidSmaller),
    ("macaddr_in", Function::MacaddrIn),
    ("macaddr8_in", Function::Macaddr8In),
    ("macaddr8_set7bit", Function::MacSet7),
    ("macaddr_not", Function::MacNot),
    ("macaddr8_not", Function::Mac8Not),
    ("trunc", Function::MacTrunc),
    ("bpcharin", Function::BpcharIn),
    ("time_in", Function::TimeIn),
    ("timetz_in", Function::TimetzIn),
    ("interval_in", Function::IntervalIn),
    ("bit_in", Function::BitIn),
    ("varbit_in", Function::VarbitIn),
    ("varcharin", Function::VarcharIn),
    ("timestamp_in", Function::TimestampIn),
    ("timestamptz_in", Function::TimestamptzIn),
    ("date_in", Function::DateIn),
    ("inet_in", Function::InetIn),
    ("row_to_json", Function::RowToJson),
    ("json_in", Function::JsonIn),
    ("jsonb_in", Function::JsonbIn),
    ("jsonpath_in", Function::JsonPathIn),
    ("booleq", Function::BoolEq),
    ("boolne", Function::BoolNe),
    ("pg_input_is_valid", Function::InputIsValid),
    ("pg_input_error_info", Function::InputErrorInfo),
    ("pg_partition_tree", Function::PartitionTree),
    ("pg_partition_root", Function::PartitionRoot),
    ("pg_get_partkeydef", Function::PartitionKeyDef),
    (
        "pg_get_partition_constraintdef",
        Function::PartitionConstraintDef,
    ),
    ("pg_partition_ancestors", Function::PartitionAncestors),
];

impl Function {
    pub fn input_type(self) -> Option<super::types::Type> {
        use super::types::Type;
        Some(match self {
            Self::AnyArrayIn => Type::AnyArray,
            Self::AnyRangeIn => Type::AnyRange,
            Self::AnyIn => Type::Any,
            Self::AnyElementIn => Type::AnyElement,
            Self::AnyEnumIn => Type::AnyEnum,
            Self::RangeIn => Type::Int4Range,
            Self::BoolIn => Type::Bool,
            Self::ByteaIn => Type::Bytea,
            Self::CharIn => Type::Char,
            Self::NameIn => Type::Name,
            Self::Int2In => Type::Int2,
            Self::Int4In => Type::Int4,
            Self::RegprocIn => Type::Regproc,
            Self::RegclassIn => Type::Regclass,
            Self::RegprocedureIn => Type::Registered(super::reg_alias::Alias::Procedure),
            Self::RegoperIn => Type::Registered(super::reg_alias::Alias::Oper),
            Self::RegoperatorIn => Type::Registered(super::reg_alias::Alias::Operator),
            Self::RegconfigIn => Type::Registered(super::reg_alias::Alias::Config),
            Self::RegdictionaryIn => Type::Registered(super::reg_alias::Alias::Dictionary),
            Self::RegroleIn => Type::Registered(super::reg_alias::Alias::Role),
            Self::RegcollationIn => Type::Registered(super::reg_alias::Alias::Collation),
            Self::RegnamespaceIn => Type::Regnamespace,
            Self::RegtypeIn => Type::Regtype,
            Self::AclitemIn => Type::AclItem,
            Self::TextIn => Type::Text,
            Self::Int8In => Type::Int8,
            Self::Float4In => Type::Float4,
            Self::Float8In => Type::Float8,
            Self::NumericIn => Type::Numeric,
            Self::TsVectorIn => Type::TsVector,
            Self::TsQueryIn => Type::TsQuery,
            Self::TxidSnapshotIn => Type::TxidSnapshot,
            Self::PgLsnIn => Type::PgLsn,
            Self::UuidIn => Type::Uuid,
            Self::OidIn => Type::Oid,
            Self::CstringIn => Type::Cstring,
            Self::Int2VectorIn => Type::Scalar(super::discovery::Kind::Int2Vector),
            Self::OidVectorIn => Type::Scalar(super::discovery::Kind::OidVector),
            Self::XmlIn => Type::Scalar(super::discovery::Kind::Xml),
            Self::PointIn => Type::Scalar(super::discovery::Kind::Point),
            Self::LsegIn => Type::Scalar(super::discovery::Kind::Lseg),
            Self::PathIn => Type::Scalar(super::discovery::Kind::Path),
            Self::BoxIn => Type::Scalar(super::discovery::Kind::Box),
            Self::PolygonIn => Type::Scalar(super::discovery::Kind::Polygon),
            Self::LineIn => Type::Scalar(super::discovery::Kind::Line),
            Self::CidrIn => Type::Scalar(super::discovery::Kind::Cidr),
            Self::CircleIn => Type::Scalar(super::discovery::Kind::Circle),
            Self::MoneyIn => Type::Scalar(super::discovery::Kind::Money),
            Self::Macaddr8In => Type::Scalar(super::discovery::Kind::Macaddr8),
            Self::TidIn => super::tid::TYPE,
            Self::XidIn => super::txid::XID,
            Self::Xid8In => super::txid::XID8,
            Self::PgSnapshotIn => super::txid::PG_SNAPSHOT,
            Self::CidIn => Type::Scalar(super::discovery::Kind::Cid),
            Self::MacaddrIn => Type::Scalar(super::discovery::Kind::Macaddr),
            Self::BpcharIn => Type::Scalar(super::discovery::Kind::Bpchar),
            Self::TimetzIn => Type::Timetz(None),
            Self::TimeIn => Type::Scalar(super::discovery::Kind::Time),
            Self::IntervalIn => Type::Scalar(super::discovery::Kind::Interval),
            Self::BitIn => Type::Bit(None),
            Self::VarbitIn => Type::Varbit(None),
            Self::VarcharIn => Type::Varchar(None),
            Self::TimestampIn => Type::Timestamp(None),
            Self::TimestamptzIn => Type::Timestamptz(None),
            Self::DateIn => Type::Date,
            Self::InetIn => Type::Inet,
            Self::JsonIn => Type::Json,
            Self::JsonbIn => Type::Jsonb,
            Self::JsonPathIn => super::jsonpath::TYPE,
            _ => return None,
        })
    }
}

pub fn input_functions() -> impl Iterator<Item = (super::types::Type, Function)> {
    FUNCTIONS
        .iter()
        .filter_map(|(_, function)| function.input_type().map(|ty| (ty, *function)))
        // Refcursor shares the text I/O routines, including their declared result type.
        .chain([(super::types::Type::RefCursor, Function::TextIn)])
        .chain(
            super::domains::ALL
                .into_iter()
                .map(|domain| (super::types::Type::Domain(domain), Function::DomainIn)),
        )
        .chain(
            super::ranges::KINDS
                .into_iter()
                .map(|kind| (super::types::Type::Range(kind), Function::RangeIn)),
        )
        .chain(
            super::array::Element::ALL
                .iter()
                .copied()
                .map(|element| (super::types::Type::Array(element), Function::ArrayIn)),
        )
}

pub(super) fn version() -> String {
    format!(
        "Squeal {} on {}-{}, {}-bit",
        include_str!("../../../VERSION").trim(),
        std::env::consts::ARCH,
        std::env::consts::OS,
        usize::BITS
    )
}

pub fn named(name: &str) -> Option<Function> {
    FUNCTIONS
        .iter()
        .find_map(|(candidate, function)| (*candidate == name).then_some(*function))
}

pub fn name_for_oid(oid: u32) -> Option<&'static str> {
    if matches!(oid, 883 | 2085 | 2086) {
        return Some("substr");
    }
    match oid {
        1810 | 1812 => return Some("bit_length"),
        2331 => return Some("unnest"),
        6339..=6341 => return Some("random"),
        6331 => return Some("to_bin"),
        6333 => return Some("to_oct"),
        2090 => return Some("to_hex"),
        2009 => return Some("like_escape"),
        879 => return Some("lpad"),
        880 => return Some("rpad"),
        3032 => return Some("get_bit"),
        3033 => return Some("set_bit"),
        6162 => return Some("bit_count"),
        1698 | 2014 => return Some("position"),
        2763..=2764 => return Some("regexp_matches"),
        2765..=2766 => return Some("regexp_split_to_table"),
        2767..=2768 => return Some("regexp_split_to_array"),
        3396..=3397 => return Some("regexp_match"),
        6254..=6256 => return Some("regexp_count"),
        6257..=6262 => return Some("regexp_instr"),
        6263..=6264 => return Some("regexp_like"),
        6265..=6269 => return Some("regexp_substr"),
        6382 => return Some("reverse"),
        875 | 6195 => return Some("ltrim"),
        876 | 6196 => return Some("rtrim"),
        884 | 2015 => return Some("btrim"),
        6430 => return Some("uuidv7"),
        384 => return Some("array_to_string"),
        219 => return Some("float8mi"),
        1394..=1398 | 1705 => return Some("abs"),
        3166 => return Some("pg_size_pretty"),
        2508 => return Some("pg_get_constraintdef"),
        2509 => return Some("pg_get_expr"),
        3530 => return Some("enum_range"),
        5045 => return Some("gcd"),
        5047 => return Some("lcm"),
        3922 => return Some("int4range_subdiff"),
        3923 => return Some("int8range_subdiff"),
        3924 => return Some("numrange_subdiff"),
        3925 => return Some("daterange_subdiff"),
        3929 => return Some("tsrange_subdiff"),
        3930 => return Some("tstzrange_subdiff"),
        _ => {}
    }
    if oid == 4112 {
        return Some("trunc");
    }
    // The bytea overload shares the text function's binder and evaluator.
    if oid == 2321 {
        return Some("md5");
    }
    FUNCTIONS
        .iter()
        .find_map(|(name, function)| (*function as u32 == oid).then_some(*name))
        .or_else(|| super::type_metadata::name(oid))
        .or_else(|| super::aggregate_catalog::name(oid).map(|(name, _)| name))
        .or_else(|| super::conversion_catalog::procedure(oid).map(|(name, _)| name))
        .or_else(|| super::engine::catalog_links::procedure_name(oid))
}

pub(super) fn explicit_schemas(context: super::types::EvaluationContext<'_>) -> Vec<&str> {
    let fallback = if context.search_path == super::SearchPath::Public {
        "public"
    } else {
        ""
    };
    let mut schemas = Vec::new();
    for item in context.path_text.unwrap_or(fallback).split(',') {
        let name = match item.trim() {
            "\"$user\"" => {
                let role = context.role_oid.unwrap_or(10);
                let Some((name, _)) = context
                    .relations
                    .and_then(|r| r.role_oids.iter().find(|(_, id)| **id == role))
                else {
                    continue;
                };
                name.as_str()
            }
            name => name,
        };
        let visible = context
            .relations
            .and_then(|r| r.schema_grants.get(name))
            .map_or_else(
                || matches!(name, "public" | "pg_catalog" | "information_schema"),
                |flags| context.role_oid.is_none() || flags & 1 != 0,
            );
        if visible && !schemas.contains(&name) {
            schemas.push(name);
        }
    }
    schemas
}

pub(super) fn current_schemas(
    context: super::types::EvaluationContext,
    implicit: bool,
) -> super::types::Value {
    use super::{
        array::{Array, Dimension, Element},
        types::Value,
    };
    let mut schemas = explicit_schemas(context);
    if implicit && !schemas.contains(&"pg_catalog") {
        schemas.insert(0, "pg_catalog");
    }
    let values: Vec<_> = schemas.into_iter().map(|s| Value::Text(s.into())).collect();
    let dimensions = if values.is_empty() {
        Vec::new()
    } else {
        vec![Dimension {
            length: values.len(),
            lower: 1,
        }]
    };
    Value::Array(Box::new(Array {
        element: Element::Name,
        dimensions,
        values,
    }))
}

pub(super) fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    format!("{:x}", Md5::digest(bytes))
}

pub(super) fn text_left(mut text: String, count: i32) -> String {
    let end = if count < 0 {
        text.char_indices()
            .rev()
            .nth(count.unsigned_abs() as usize - 1)
            .map_or(0, |(offset, _)| offset)
    } else {
        text.char_indices()
            .nth(count as usize)
            .map_or(text.len(), |(offset, _)| offset)
    };
    if end < text.len() {
        text.truncate(end);
        // Retained text is charged by length, including in projected index keys.
        text.shrink_to_fit();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, Value, run};

    #[tokio::test]
    async fn inventory_functions_execute_and_keep_distinct_identities() {
        let mut catalog = Catalog::default();
        for (index, (name, function)) in FUNCTIONS.iter().enumerate() {
            assert!(FUNCTIONS[..index].iter().all(|(prior_name, prior)| {
                name != prior_name && *function as u32 != *prior as u32
            }));
            if matches!(
                function,
                Function::EnumFirst | Function::EnumLast | Function::EnumRange
            ) {
                let mut db = Catalog::default();
                run("CREATE TYPE shade AS ENUM ('red')", &mut db).unwrap();
                let rows = run(&format!("SELECT {name}(NULL::shade)"), &mut db)
                    .unwrap()
                    .rows;
                assert_eq!(
                    rows[0][0].wire().unwrap(),
                    if *function == Function::EnumRange {
                        "{red}"
                    } else {
                        "red"
                    }
                );
                continue;
            }
            if matches!(
                function,
                Function::PartitionAncestors | Function::PartitionTree
            ) {
                assert!(
                    run(&format!("SELECT * FROM {name}(NULL)"), &mut catalog)
                        .unwrap()
                        .rows
                        .is_empty()
                );
                continue;
            }
            if matches!(
                function,
                Function::GenRandomUuid | Function::UuidV4 | Function::UuidV7
            ) {
                let result = run(&format!("SELECT {name}()"), &mut catalog).unwrap();
                assert!(
                    matches!(result.rows.as_slice(),[row] if matches!(row.as_slice(),[Value::Uuid(_)]))
                );
                continue;
            }
            if matches!(function, Function::Notify | Function::QueueUsage) {
                let sql = if *function == Function::Notify {
                    "SELECT pg_notify('c','p')"
                } else {
                    "SELECT pg_notification_queue_usage()"
                };
                let db =
                    std::sync::Arc::new(tokio::sync::Mutex::new(crate::sql::Database::memory()));
                let mut session = crate::sql::Session::new(db);
                let (result, _) = session.query(sql).await.unwrap();
                assert_eq!(result.columns[0].name, *name);
                continue;
            }
            if *function == Function::Pi {
                let result = run(&format!("SELECT {name}()"), &mut catalog).unwrap();
                assert!(
                    matches!(&result.rows[0][0], Value::Float8(value) if value.get()==std::f64::consts::PI)
                );
                continue;
            }
            if *function == Function::Random {
                let result = run(&format!("SELECT {name}()"), &mut catalog).unwrap();
                assert!(
                    matches!(&result.rows[0][0], Value::Float8(value) if (0.0..1.0).contains(&value.get()))
                );
                continue;
            }
            if *function == Function::Now {
                assert_eq!(
                    run("SELECT now()", &mut catalog).err().unwrap().code,
                    "XX000"
                );
                continue;
            }
            if *function == Function::ShmemAllocationsNuma {
                assert_eq!(
                    run(&format!("SELECT * FROM {name}()"), &mut catalog)
                        .err()
                        .unwrap()
                        .code,
                    "XX000"
                );
                continue;
            }
            let sql = match function {
                Function::SchemaPrivilege => format!("SELECT {name}(NULL,NULL,NULL)"),
                Function::SetSeed | Function::RandomNormal => {
                    format!("SELECT {name}(NULL::float8)")
                }
                Function::AmValidate | Function::UserById => format!("SELECT {name}(NULL::oid)"),
                Function::ArrayLength => format!("SELECT {name}(NULL::int[],1)"),
                Function::ArrayToString => format!("SELECT {name}(NULL::int[],NULL)"),
                Function::DescribeObject => format!("SELECT {name}(NULL,NULL,NULL)"),
                Function::MacTrunc => format!("SELECT {name}(NULL::macaddr)"),
                Function::CircleArea | Function::Center => format!("SELECT {name}(NULL::circle)"),
                Function::Version
                | Function::UnicodeVersion
                | Function::NumaAvailable
                | Function::DatabaseEncoding => {
                    format!("SELECT {name}()")
                }
                Function::ArrayDims | Function::Cardinality => {
                    format!("SELECT {name}(NULL::int[])")
                }
                Function::ArrayLower | Function::ArrayUpper => {
                    format!("SELECT {name}(NULL::int[],1)")
                }
                Function::Overlay => format!("SELECT {name}(NULL PLACING NULL FROM NULL)"),
                Function::Position => format!("SELECT {name}(NULL IN NULL)"),
                Function::IsNormalized
                | Function::TidEq
                | Function::TidNe
                | Function::TidLt
                | Function::TidGt
                | Function::TidLe
                | Function::TidGe
                | Function::BtTidCmp
                | Function::TidLarger
                | Function::TidSmaller
                | Function::ConvertFrom
                | Function::ConvertTo
                | Function::Point
                | Function::CircleDistance
                | Function::CircleEq
                | Function::CircleNe
                | Function::CircleLt
                | Function::CircleGt
                | Function::CircleLe
                | Function::CircleGe
                | Function::Line
                | Function::Lseg
                | Function::LineEq
                | Function::ToTsQuery
                | Function::PhraseToTsQuery
                | Function::TsLexize
                | Function::ToTsVector
                | Function::SetWeight
                | Function::ArrayPosition
                | Function::PgGetRuledef
                | Function::FormatType
                | Function::ShobjDescription
                | Function::ObjDescription
                | Function::ColDescription
                | Function::IndexAmProperty
                | Function::IndexProperty
                | Function::PgGetExpr => {
                    format!("SELECT {name}(NULL,NULL)")
                }
                Function::BitCount => format!("SELECT {name}(NULL::bytea)"),
                Function::GetBit | Function::GetByte => format!("SELECT {name}(NULL::bytea,NULL)"),
                Function::IndexColumnProperty => format!("SELECT {name}(NULL::regclass,NULL,NULL)"),
                Function::SetBit | Function::SetByte => {
                    format!("SELECT {name}(NULL::bytea,NULL,NULL)")
                }
                Function::ToChar => format!("SELECT {name}(NULL::integer,NULL)"),
                Function::Lpad
                | Function::Rpad
                | Function::StrPos
                | Function::TextRight
                | Function::ToDate
                | Function::ToNumber
                | Function::ConcatWs
                | Function::Decode
                | Function::Encode
                | Function::RegexpMatch
                | Function::RegexpSplitToArray
                | Function::RegexpCount
                | Function::RegexpInstr
                | Function::LikeEscape
                | Function::RegexpLike
                | Function::RegexpSubstr
                | Function::Substr
                | Function::Repeat => {
                    format!("SELECT {name}(NULL,NULL)")
                }
                Function::Translate
                | Function::Convert
                | Function::TsRankCd
                | Function::Replace
                | Function::SplitPart => {
                    format!("SELECT {name}(NULL,NULL,NULL)")
                }
                Function::RegexpReplace => format!("SELECT {name}(NULL,NULL,NULL,NULL)"),
                Function::Gcd | Function::Lcm => format!("SELECT {name}(NULL,1)"),
                Function::CurrTid => format!("SELECT {name}(NULL,NULL)"),
                Function::ToBin | Function::ToOct | Function::ToHex => format!("SELECT {name}(-1)"),
                Function::FilenodeRelation => format!("SELECT {name}(NULL::oid,NULL::oid)"),
                Function::RelationFilenode | Function::RelationSize => {
                    format!("SELECT {name}(NULL::regclass)")
                }
                Function::CashLarger | Function::CashSmaller => format!("SELECT {name}(NULL,NULL)"),
                Function::CashWords => format!("SELECT {name}(NULL)"),
                Function::ColumnCompression => format!("SELECT {name}(NULL::text)"),
                Function::SizePretty => format!("SELECT {name}(NULL::int8)"),
                Function::Abs => format!("SELECT {name}(-2)"),
                Function::Masklen => format!("SELECT {name}('::1/64'::inet)"),
                Function::Upper => format!("SELECT {name}('azé雪')"),
                Function::Lower => format!("SELECT {name}('AZÉ雪')"),
                Function::Length
                | Function::CharLength
                | Function::OctetLength
                | Function::BitLength => {
                    format!("SELECT {name}('aé雪')")
                }
                Function::TextLeft => format!("SELECT {name}('aé雪', -1)"),
                Function::DomainIn => format!(
                    "SELECT {name}(NULL,{},-1)",
                    super::super::domains::Domain::CardinalNumber.oid()
                ),
                Function::EnumIn => format!("SELECT {name}(NULL,0)"),
                Function::BoolEq | Function::BoolNe => format!("SELECT {name}(true, false)"),
                Function::InputIsValid => format!("SELECT {name}('true', 'bool')"),
                Function::InputErrorInfo => format!("SELECT * FROM {name}('true', 'bool')"),
                Function::NumericIn
                | Function::ArrayIn
                | Function::RangeIn
                | Function::AnyRangeIn
                | Function::TimeIn
                | Function::TimetzIn
                | Function::IntervalIn
                | Function::BpcharIn
                | Function::BitIn
                | Function::VarbitIn
                | Function::VarcharIn
                | Function::TimestampIn
                | Function::TimestamptzIn => {
                    format!("SELECT {name}(NULL, 0, -1)")
                }
                _ => format!("SELECT {name}(NULL)"),
            };
            let expected = match function {
                Function::Concat => vec![Value::Text(String::new())],
                Function::NumaAvailable => vec![Value::Bool(false)],
                Function::Version => vec![Value::Text(version())],
                Function::UnicodeVersion => vec![Value::Text("16.0".into())],
                Function::DatabaseEncoding => vec![Value::Text("UTF8".into())],
                Function::Abs => vec![Value::Integer(2)],
                Function::ToBin => vec![Value::Text("1".repeat(32))],
                Function::ToOct => vec![Value::Text("37777777777".into())],
                Function::ToHex => vec![Value::Text("ffffffff".into())],
                Function::Masklen => vec![Value::Integer(64)],
                Function::Upper => vec![Value::Text("AZé雪".into())],
                Function::Lower => vec![Value::Text("azÉ雪".into())],
                Function::BitLength => vec![Value::Integer(48)],
                Function::OctetLength => vec![Value::Integer(6)],
                Function::Length | Function::CharLength => vec![Value::Integer(3)],
                Function::TextLeft => vec![Value::Text("aé".into())],
                Function::BoolEq => vec![Value::Bool(false)],
                Function::BoolNe | Function::InputIsValid => vec![Value::Bool(true)],
                Function::InputErrorInfo => vec![Value::Null; 4],
                _ => vec![Value::Null],
            };
            assert_eq!(run(&sql, &mut catalog).unwrap().rows, vec![expected]);
        }
    }

    #[tokio::test]
    async fn current_schemas_follows_the_session_path_and_returns_name_arrays() {
        use crate::sql::{Database, Session};
        use std::sync::Arc;
        use tokio::sync::Mutex;
        let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
        for (path, visible, implicit, names) in [
            (
                "public",
                "{public}",
                "{pg_catalog,public}",
                vec![vec![Value::Text("public".into())]],
            ),
            ("''", "{}", "{pg_catalog}", vec![]),
        ] {
            session
                .query(&format!("SET search_path TO {path}"))
                .await
                .unwrap();
            let result = session.query("SELECT current_schemas(false), pg_catalog.current_schemas(true)::text, current_schemas(NULL)").await.unwrap().0;
            assert_eq!(result.columns[0].name, "current_schemas");
            assert_eq!(result.columns[0].ty.oid(), 1003);
            let Value::Array(value) = &result.rows[0][0] else {
                panic!("expected name[]")
            };
            assert_eq!(
                crate::sql::array::output(value, Default::default()),
                visible
            );
            let encoded = crate::sql::array::encode(value).unwrap();
            assert_eq!(&encoded[8..12], &19i32.to_be_bytes());
            assert_eq!(
                crate::sql::array::decode(&encoded, value.element).unwrap(),
                **value
            );
            assert_eq!(result.rows[0][1], Value::Text(implicit.into()));
            assert_eq!(result.rows[0][2], Value::Null);
            let output = session
                .query(
                    "SELECT nspname FROM pg_namespace WHERE nspname = ANY (current_schemas(false))",
                )
                .await
                .unwrap()
                .0;
            assert_eq!(output.rows, names);
        }
        for args in ["", "1", "true, false"] {
            assert_eq!(
                session
                    .query(&format!("SELECT current_schemas({args})"))
                    .await
                    .err()
                    .unwrap()
                    .code,
                "42883"
            );
        }
    }

    #[test]
    fn left_counts_unicode_scalars_at_both_ends() {
        for (count, expected) in [
            (i32::MIN, ""),
            (-4, ""),
            (-3, "a"),
            (-1, "aé雪"),
            (0, ""),
            (2, "aé"),
            (4, "aé雪𐐀"),
            (i32::MAX, "aé雪𐐀"),
        ] {
            assert_eq!(text_left("aé雪𐐀".into(), count), expected);
        }
    }

    #[test]
    fn unsupported_functions_and_wrong_call_contexts_fail() {
        let mut catalog = Catalog::default();
        for sql in [
            "SELECT version(1)",
            "SELECT boolout(true)",
            "SELECT booleq(true)",
            "SELECT pg_input_error_info('true', 'bool')",
            "SELECT * FROM booleq(true, false)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42883", "{sql}");
        }
    }
}
