use super::types::*;

macro_rules! scalar_types {
    ($($kind:ident, $name:literal, $display:literal, $oid:literal, $elem:literal, $array:literal, $size:literal;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize, serde::Serialize)]
        pub enum Kind { $($kind,)+ }
        pub const KINDS: [Kind; 14] = [$(Kind::$kind,)+];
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
    Xml, "xml", "xml", 142, 0, 143, -1;
    Point, "point", "point", 600, 701, 1017, 16;
    Lseg, "lseg", "lseg", 601, 600, 1018, 32;
    Path, "path", "path", 602, 0, 1019, -1;
    Box, "box", "box", 603, 600, 1020, 32;
    Polygon, "polygon", "polygon", 604, 0, 1027, -1;
    Line, "line", "line", 628, 701, 629, 24;
    Cidr, "cidr", "cidr", 650, 0, 651, -1;
    Circle, "circle", "circle", 718, 0, 719, 24;
    Money, "money", "money", 790, 0, 791, 8;
    Macaddr, "macaddr", "macaddr", 829, 0, 1040, 6;
    Bpchar, "bpchar", "character", 1042, 0, 1014, -1;
    Time, "time", "time without time zone", 1083, 0, 1183, 8;
    Interval, "interval", "interval", 1186, 0, 1187, 16;
}

impl Kind {
    pub fn delimiter(self) -> u8 {
        if self == Self::Box { b';' } else { b',' }
    }
    pub fn parse(self, text: &str, typmod: i32) -> Result<Value> {
        if text.len() > 1024 * 1024 || text.contains(char::from(0)) {
            return Err(SqlError::new("54000", "invalid or oversized scalar input"));
        }
        let canonical = match self {
            Self::Time | Self::Interval => super::clock_types::parse(self, text, typmod)?,
            Self::Cidr | Self::Macaddr | Self::Money => super::address_money::parse(self, text)?,
            Self::Bpchar if typmod >= 4 => {
                let width = (typmod - 4) as u32;
                if width > 1024 * 1024 {
                    return Err(SqlError::new("54000", "character width limit exceeded"));
                }
                let mut value = super::varchar::input(text.into(), Some(width), false)?;
                value.extend(std::iter::repeat_n(
                    ' ',
                    width as usize - value.chars().count(),
                ));
                value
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

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if (matches!(source, Type::Scalar(_)) || matches!(target, Type::Scalar(_)))
        && source != target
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
