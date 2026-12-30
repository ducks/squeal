//! Native single-key btree_gin classes. Strategy numbers follow B-tree order.
use super::types::*;

pub type Class = (&'static str, i32, [u32; 5]);
// PostgreSQL 18.7 pg_operator identities for the class comparison types.
pub const CLASSES: &[Class] = &[
    ("int2_ops", 21, [95, 522, 94, 524, 520]),
    ("int4_ops", 23, [97, 523, 96, 525, 521]),
    ("int8_ops", 20, [412, 414, 410, 415, 413]),
    ("float4_ops", 700, [622, 624, 620, 625, 623]),
    ("float8_ops", 701, [672, 673, 670, 675, 674]),
    ("money_ops", 790, [902, 904, 900, 905, 903]),
    ("oid_ops", 26, [609, 611, 607, 612, 610]),
    ("timestamp_ops", 1114, [2062, 2063, 2060, 2065, 2064]),
    ("timestamptz_ops", 1184, [1322, 1323, 1320, 1325, 1324]),
    ("time_ops", 1083, [1110, 1111, 1108, 1113, 1112]),
    ("date_ops", 1082, [1095, 1096, 1093, 1098, 1097]),
    ("interval_ops", 1186, [1332, 1333, 1330, 1335, 1334]),
    ("macaddr_ops", 829, [1222, 1223, 1220, 1225, 1224]),
    ("macaddr8_ops", 774, [3364, 3365, 3362, 3367, 3366]),
    ("inet_ops", 869, [1203, 1204, 1201, 1206, 1205]),
    ("cidr_ops", 650, [1203, 1204, 1201, 1206, 1205]),
    ("text_ops", 25, [664, 665, 98, 667, 666]),
    ("varchar_ops", 1043, [664, 665, 98, 667, 666]),
    ("char_ops", 18, [631, 632, 92, 634, 633]),
    ("bytea_ops", 17, [1957, 1958, 1955, 1960, 1959]),
    ("bit_ops", 1560, [1786, 1788, 1784, 1789, 1787]),
    ("varbit_ops", 1562, [1806, 1808, 1804, 1809, 1807]),
    ("numeric_ops", 1700, [1754, 1755, 1752, 1757, 1756]),
    ("uuid_ops", 2950, [2974, 2976, 2972, 2977, 2975]),
    ("name_ops", 19, [660, 661, 93, 663, 662]),
    ("bool_ops", 16, [58, 1694, 91, 1695, 59]),
    ("bpchar_ops", 1042, [1058, 1059, 1054, 1061, 1060]),
];
// Each class owns a family and five search entries.
const WIDTH: u32 = 7;
pub const COUNT: usize = 1 + CLASSES.len() * WIDTH as usize;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installation {
    pub extension_oid: u32,
    pub comment: Option<String>,
}

impl Installation {
    pub fn ids(&self) -> impl Iterator<Item = u32> {
        self.extension_oid..self.extension_oid.saturating_add(COUNT as u32)
    }
    pub fn classes(&self) -> impl Iterator<Item = (u32, Class)> {
        let start = self.extension_oid;
        CLASSES
            .iter()
            .copied()
            .enumerate()
            .map(move |(i, c)| (start + 1 + i as u32 * WIDTH, c))
    }
    pub fn class(&self, ty: Type) -> Option<u32> {
        self.classes()
            .find(|(_, c)| c.1 == ty.oid())
            .map(|(oid, _)| oid)
    }
    pub fn validate_class(&self, oid: u32) -> Option<bool> {
        let (_, (_, input, ops)) = self.classes().find(|(id, _)| *id == oid)?;
        Some(
            input > 0
                && ops
                    .iter()
                    .enumerate()
                    .all(|(i, op)| *op != 0 && !ops[..i].contains(op))
                && self.classes().filter(|(_, c)| c.1 == input).count() == 1,
        )
    }
}
