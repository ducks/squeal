use super::types::*;

macro_rules! scalar_types {
    ($($kind:ident, $name:literal, $display:literal, $oid:literal, $elem:literal, $array:literal, $size:literal;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize, serde::Serialize)]
        pub enum Kind { $($kind,)+ }
        pub const KINDS: [Kind; 23] = [$(Kind::$kind,)+];
        impl Kind {
            pub fn name(self)-> &'static str { match self { $(Self::$kind => $name,)+ } }
            pub fn display_name(self)-> &'static str { match self { $(Self::$kind => $display,)+ } }
            pub fn array_name(self)-> &'static str { match self { $(Self::$kind => concat!("_", $name),)+ } }
            pub fn array_display_name(self)-> &'static str { match self { $(Self::$kind => concat!($display, "[]"),)+ } }
            pub fn oid(self)->i32 { match self { $(Self::$kind => $oid,)+ } }
            pub fn element_oid(self)->i32 { match self { $(Self::$kind => $elem,)+ } }
            pub fn array_oid(self)->i32 { match self { $(Self::$kind => $array,)+ } }
            pub fn size(self)->i16 { match self { $(Self::$kind => $size,)+ } }
        }
    };
}
scalar_types! {
    Int2Vector, "int2vector", "int2vector", 22, 21, 1006, -1;
    Xid,"xid","xid",28,0,1011,4;
    Xid8,"xid8","xid8",5069,0,271,8;
    PgSnapshot,"pg_snapshot","pg_snapshot",5038,0,5039,-1;
    Cid, "cid", "cid", 29, 0, 1012, 4;
    Tid, "tid", "tid", 27, 0, 1010, 6;
    OidVector, "oidvector", "oidvector", 30, 26, 1013, -1;
    Xml, "xml", "xml", 142, 0, 143, -1;
    Point, "point", "point", 600, 701, 1017, 16;
    Lseg, "lseg", "lseg", 601, 600, 1018, 32;
    Path, "path", "path", 602, 0, 1019, -1;
    Box, "box", "box", 603, 600, 1020, 32;
    Polygon, "polygon", "polygon", 604, 0, 1027, -1;
    Line, "line", "line", 628, 701, 629, 24;
    Cidr, "cidr", "cidr", 650, 0, 651, -1;
    Circle, "circle", "circle", 718, 0, 719, 24;
    Macaddr8, "macaddr8", "macaddr8", 774, 0, 775, 8;
    Money, "money", "money", 790, 0, 791, 8;
    Macaddr, "macaddr", "macaddr", 829, 0, 1040, 6;
    Bpchar, "bpchar", "character", 1042, 0, 1014, -1;
    Time, "time", "time without time zone", 1083, 0, 1183, 8;
    Interval, "interval", "interval", 1186, 0, 1187, 16;
    JsonPath, "jsonpath", "jsonpath", 4072, 0, 4073, -1;
}

impl Kind {
    pub fn delimiter(self) -> u8 {
        if self == Self::Box { b';' } else { b',' }
    }
    pub fn parse(self, text: &str, typmod: i32) -> Result<Value> {
        self.parse_with_context(text, typmod, EvaluationContext::default())
    }
    pub(super) fn parse_with_context(
        self,
        text: &str,
        typmod: i32,
        context: EvaluationContext,
    ) -> Result<Value> {
        if text.len() > 1024 * 1024 || text.contains(char::from(0)) {
            return Err(SqlError::new("54000", "invalid or oversized scalar input"));
        }
        let canonical = match self {
            Self::Int2Vector | Self::OidVector => catalog_vector(self, text)?,
            Self::Time | Self::Interval => super::clock_types::parse(self, text, typmod, context)?,
            Self::JsonPath => super::jsonpath::parse(text)?,
            Self::Xid | Self::Xid8 | Self::Cid => {
                super::oid::parse_unsigned(text, false, self.name(), self == Self::Xid8)?
                    .0
                    .to_string()
            }
            Self::PgSnapshot => super::txid::input(text)?,
            Self::Tid => return super::tid::input(text),
            Self::Macaddr8 => super::mac::input8(text)?,
            Self::Cidr | Self::Macaddr | Self::Money => super::address_money::parse(self, text)?,
            Self::Bpchar if typmod >= 4 => {
                let width = (typmod - 4) as u32;
                if width > 1024 * 1024 {
                    return Err(SqlError::new("54000", "character width limit exceeded"));
                }
                return super::varchar::character(text.into(), width, false);
            }
            Self::Bpchar => text.into(),
            Self::Xml => {
                if text.contains("<!DOCTYPE") || text.starts_with("<?xml ") {
                    return Err(SqlError::new(
                        "0A000",
                        "XML declarations and DTDs are unsupported",
                    ));
                }
                roxmltree::Document::parse(&format!("<content>{text}</content>"))
                    .map_err(|_| SqlError::new("2200N", "invalid XML content"))?;
                text.into()
            }
            _ => super::geometry::parse(self, text)?,
        };
        if canonical.len() > 1024 * 1024 {
            return Err(SqlError::new("54000", "scalar output limit exceeded"));
        }
        Ok(Value::Scalar(self, canonical))
    }
}

pub(super) fn vector_element(ty: Type) -> Option<super::array::Element> {
    match ty {
        Type::Scalar(Kind::Int2Vector) => Some(super::array::Element::Int2),
        Type::Scalar(Kind::OidVector) => Some(super::array::Element::Oid),
        _ => None,
    }
}

// Stored vector text is canonical decimal input with at most 10,000 elements.
pub(super) fn vector_values(text: &str) -> Result<Vec<Value>> {
    text.split_ascii_whitespace().map(vector_item).collect()
}

fn vector_item(item: &str) -> Result<Value> {
    item.parse::<i64>()
        .map(Value::Integer)
        .map_err(|_| SqlError::new("XX000", "invalid catalog vector element"))
}

pub(super) fn vector_at(text: &str, index: i64) -> Result<Value> {
    // int2vector and oidvector have a fixed lower bound of zero.
    let Ok(index) = usize::try_from(index) else {
        return Ok(Value::Null);
    };
    text.split_ascii_whitespace()
        .nth(index)
        .map_or(Ok(Value::Null), vector_item)
}

fn catalog_vector(kind: Kind, mut input: &str) -> Result<String> {
    let mut values = Vec::new();
    loop {
        input = input.trim_start_matches(|c: char| matches!(c, ' ' | '\t'..='\r'));
        if input.is_empty() {
            return Ok(values.join(" "));
        }
        if values.len() == 10_000 {
            return Err(SqlError::new(
                "54000",
                "catalog vector element limit exceeded",
            ));
        }
        if kind == Kind::OidVector {
            let (value, tail) = super::oid::parse_number(input, true)?;
            values.push(value.to_string());
            input = tail;
        } else {
            // int2vectorin requires a literal space after each decimal token.
            let sign = usize::from(input.starts_with(['+', '-']));
            let digits = input[sign..].bytes().take_while(u8::is_ascii_digit).count();
            let (token, tail) = input.split_at(sign + digits);
            let invalid = || {
                SqlError::new(
                    "22P02",
                    format!("invalid input syntax for type smallint: \"{input}\""),
                )
            };
            if digits == 0 {
                return Err(invalid());
            }
            let value = token.parse::<i16>().map_err(|_| {
                SqlError::new(
                    "22003",
                    format!("value \"{input}\" is out of range for type smallint"),
                )
            })?;
            if !tail.is_empty() && !tail.starts_with(' ') {
                return Err(invalid());
            }
            values.push(value.to_string());
            input = tail;
        }
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if super::money::has_cast(source, target)
        || vector_element(source).map(Type::Array) == Some(target)
    {
        return Ok(());
    }
    let source = if matches!(source, Type::TimeModified(_) | Type::IntervalModified(_)) {
        source.base_type()
    } else {
        source
    };
    let target = if matches!(target, Type::TimeModified(_) | Type::IntervalModified(_)) {
        target.base_type()
    } else {
        target
    };
    if target.base_type() == Type::Scalar(Kind::Bpchar)
        && (source.base_type() == Type::Scalar(Kind::Bpchar) || matches!(source, Type::Collated(_)))
    {
        return Ok(());
    }
    if (matches!(source, Type::Scalar(_)) || matches!(target, Type::Scalar(_)))
        && source != target
        && !matches!(
            (source, target),
            (
                Type::Scalar(Kind::Interval)
                    | Type::Timestamptz(_)
                    | Type::Timestamp(_)
                    | Type::Timetz(_),
                Type::Scalar(Kind::Time)
            ) | (Type::Scalar(Kind::Time), Type::Scalar(Kind::Interval))
        )
        && (source, target) != (super::txid::XID8, super::txid::XID)
        && !(source.is_mac() && target.is_mac())
        && !matches!(
            (source, target),
            (
                Type::Text | Type::Varchar(_) | Type::Unknown | Type::Cstring | Type::Name,
                Type::Scalar(_)
            ) | (Type::Scalar(_), Type::Text | Type::Varchar(_) | Type::Name)
        )
    {
        return Err(SqlError::new(
            "42846",
            format!("cannot cast type {} to {}", source.name(), target.name()),
        ));
    }
    Ok(())
}

// oidvector compares argument count before elements. Canonical unsigned
// decimal tokens compare numerically by digit count, then by byte order.
pub(super) fn oid_vector_order(a: &str, b: &str) -> std::cmp::Ordering {
    let left = a.split_ascii_whitespace();
    let right = b.split_ascii_whitespace();
    left.clone()
        .count()
        .cmp(&right.clone().count())
        .then_with(|| left.map(|s| (s.len(), s)).cmp(right.map(|s| (s.len(), s))))
}
