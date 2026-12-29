use super::bind::{Bound, Kind, coerce_with_context};
use super::types::*;

pub(super) fn bind_bitwise(
    op: &str,
    a: Bound,
    b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    use Type::{Int2, Int4, Int8, Unknown};
    let ty = match (a.ty, b.ty) {
        (Int8, Int8 | Int4 | Int2 | Unknown) | (Int4 | Int2 | Unknown, Int8) => Int8,
        (Int4, Int4 | Int2 | Unknown) | (Int2 | Unknown, Int4) => Int4,
        (Int2, Int2 | Unknown) | (Unknown, Int2) => Int2,
        _ => {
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
    };
    Ok(Bound {
        kind: Kind::Binary(
            op.into(),
            Box::new(coerce_with_context(a, ty, context)?),
            Box::new(coerce_with_context(b, ty, context)?),
        ),
        ty,
        label: "?column?".into(),
    })
}

pub(super) fn bind_gcd_lcm(
    name: &str,
    inputs: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let diagnostic = |args: &[Bound], code, failure| {
        let signature = args
            .iter()
            .map(|arg| arg.ty.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        SqlError::new(code, format!("function {name}({signature}) {failure}")).at(position)
    };
    let [a, b]: [Bound; 2] = inputs
        .try_into()
        .map_err(|args: Vec<Bound>| diagnostic(&args, "42883", "does not exist"))?;
    let types = [a.ty.domain_base(), b.ty.domain_base()];
    if !types.iter().all(|ty| {
        matches!(
            ty.numeric_base(),
            Type::Unknown | Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric
        )
    }) {
        return Err(diagnostic(&[a, b], "42883", "does not exist"));
    }
    let ty = if types.iter().any(|ty| ty.numeric_base() == Type::Numeric) {
        use super::numeric::rounding::Op;
        let op = if name == "gcd" { Op::Gcd } else { Op::Lcm };
        return op.bind(name, vec![a, b]).map_err(|e| e.at(position));
    } else if types.contains(&Type::Int8) {
        Type::Int8
    } else if types.contains(&Type::Int4) {
        Type::Int4
    } else {
        return Err(diagnostic(&[a, b], "42725", "is not unique"));
    };
    Ok(Bound {
        kind: Kind::Binary(
            name.into(),
            Box::new(coerce_with_context(a, ty, context)?),
            Box::new(coerce_with_context(b, ty, context)?),
        ),
        ty,
        label: name.into(),
    })
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if matches!(
        (source, target),
        (Type::Int2, Type::Bool) | (Type::Bool | Type::Oid | Type::Regproc, Type::Int2)
    ) {
        return Err(SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                source.display_name(),
                target.display_name()
            ),
        ));
    }
    Ok(())
}

pub(super) fn binary(op: &str, left: Value, right: Value, ty: Type) -> Result<Value> {
    let (x, y) = match (left, right) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Integer(x), Value::Integer(y)) => (x, y),
        _ => return Err(SqlError::new("XX000", "invalid integer operands")),
    };
    let value = match op {
        // The magnitude of a signed minimum fits only in the unsigned width.
        "gcd" => i64::try_from(gcd(x.unsigned_abs(), y.unsigned_abs())).ok(),
        "lcm" if x == 0 || y == 0 => Some(0),
        "lcm" => {
            let (a, b) = (x.unsigned_abs(), y.unsigned_abs());
            (a / gcd(a, b))
                .checked_mul(b)
                .and_then(|v| i64::try_from(v).ok())
        }
        "&" => Some(x & y),
        "|" => Some(x | y),
        "#" => Some(x ^ y),
        "-" => x.checked_sub(y),
        "*" => x.checked_mul(y),
        // PostgreSQL promotes int2 to int32 for the shift, then truncates.
        "<<" | ">>" => {
            let count = y as u32;
            let result = if ty == Type::Int8 {
                if op == "<<" {
                    x.wrapping_shl(count)
                } else {
                    x.wrapping_shr(count)
                }
            } else {
                let n = x as i32;
                let shifted = if op == "<<" {
                    n.wrapping_shl(count)
                } else {
                    n.wrapping_shr(count)
                };
                if ty == Type::Int2 {
                    i64::from(shifted as i16)
                } else {
                    i64::from(shifted)
                }
            };
            Some(result)
        }
        _ => return Err(SqlError::new("XX000", "invalid integer operator")),
    }
    .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?;
    cast(Value::Integer(value), Type::Int8, ty)
}

pub fn input(value: &str, ty: Type) -> Result<i64> {
    let (name, magnitude_limit) = match ty {
        Type::Int2 => ("smallint", 1_u64 << 15),
        Type::Int4 => ("integer", 1_u64 << 31),
        Type::Int8 => ("bigint", 1_u64 << 63),
        _ => return Err(SqlError::new("XX000", "invalid integer input type")),
    };
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type {name}: \"{value}\""),
        )
    };
    let range = || {
        SqlError::new(
            "22003",
            format!("value \"{value}\" is out of range for type {name}"),
        )
    };
    let bytes = value.as_bytes();
    let mut pos = 0;
    while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
        pos += 1;
    }
    let negative = bytes.get(pos) == Some(&b'-');
    if negative || bytes.get(pos) == Some(&b'+') {
        pos += 1;
    }
    let radix = if bytes.get(pos) == Some(&b'0') {
        match bytes.get(pos + 1) {
            Some(b'x' | b'X') => 16,
            Some(b'o' | b'O') => 8,
            Some(b'b' | b'B') => 2,
            _ => 10,
        }
    } else {
        10
    };
    if radix != 10 {
        pos += 2;
    }
    let first = pos;
    let mut magnitude = 0_u64;
    loop {
        match bytes.get(pos).copied() {
            Some(byte) if digit(byte, radix).is_some() => {
                // PostgreSQL checks before multiplication, but checks the final
                // signed bound only after validating trailing syntax.
                if magnitude > magnitude_limit / radix as u64 {
                    return Err(range());
                }
                magnitude = magnitude * radix as u64 + digit(byte, radix).unwrap() as u64;
                pos += 1;
            }
            Some(b'_') => {
                if radix == 10 && pos == first {
                    return Err(invalid());
                }
                pos += 1;
                if bytes.get(pos).and_then(|b| digit(*b, radix)).is_none() {
                    return Err(invalid());
                }
            }
            _ => break,
        }
    }
    if pos == first {
        return Err(invalid());
    }
    while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
        pos += 1;
    }
    if pos != bytes.len() {
        return Err(invalid());
    }
    if magnitude > magnitude_limit || (!negative && magnitude == magnitude_limit) {
        return Err(range());
    }
    Ok(if negative {
        (magnitude as i64).wrapping_neg()
    } else {
        magnitude as i64
    })
}

fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn digit(byte: u8, radix: u32) -> Option<u32> {
    let value = match byte {
        b'0'..=b'9' => (byte - b'0') as u32,
        b'a'..=b'f' => (byte - b'a' + 10) as u32,
        b'A'..=b'F' => (byte - b'A' + 10) as u32,
        _ => return None,
    };
    (value < radix).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_products_and_shifts_preserve_width() {
        use crate::sql::{Catalog, run};
        let mut catalog = Catalog::default();
        let result = run(
            "SELECT 32767::int2 * 2, (-1::int2 << 15), abs((-123)::int2)",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            result.columns.iter().map(|c| c.ty).collect::<Vec<_>>(),
            [Type::Int4, Type::Int2, Type::Int2]
        );
        assert_eq!(
            result.rows[0],
            [
                Value::Integer(65534),
                Value::Integer(-32768),
                Value::Integer(123)
            ]
        );
        for sql in [
            "SELECT 32767::int2 * 2::int2",
            "SELECT (-32768)::int2 - 1::int2",
            "SELECT abs((-32768)::int2)",
        ] {
            let err = run(sql, &mut catalog).err().unwrap();
            assert_eq!(
                (err.code, err.message.as_str()),
                ("22003", "smallint out of range")
            );
        }
    }

    #[test]
    fn smallint_stores_bounded_values_and_rejects_corrupt_catalogs() {
        use crate::sql::{Catalog, run};
        let mut catalog = Catalog::default();
        run("CREATE TABLE sizes (n smallint)", &mut catalog).unwrap();
        run(
            "INSERT INTO sizes VALUES (-32768), (32767), (NULL)",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("INSERT INTO sizes VALUES (1), (32768)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "22003"
        );
        let output = run("SELECT n FROM sizes ORDER BY n", &mut catalog).unwrap();
        assert_eq!(output.columns[0].ty, Type::Int2);
        assert_eq!(
            output.rows,
            vec![
                vec![Value::Integer(-32768)],
                vec![Value::Integer(32767)],
                vec![Value::Null]
            ]
        );
        for value in [-32769, 32768] {
            assert_eq!(
                crate::sql::parameters::validate(&[Type::Int2], &[Value::Integer(value)])
                    .unwrap_err()
                    .code,
                "22003"
            );
            let mut json = serde_json::to_value(&catalog).unwrap();
            json["tables"]["sizes"]["rows"][0][0]["Integer"] = value.into();
            let corrupt: Catalog = serde_json::from_value(json).unwrap();
            assert!(corrupt.validate().is_err());
        }
    }

    #[test]
    fn smallint_coercions_preserve_width_and_reject_missing_casts_for_null() {
        for (source, target) in [
            (Type::Int2, Type::Bool),
            (Type::Bool, Type::Int2),
            (Type::Oid, Type::Int2),
            (Type::Regproc, Type::Int2),
            (Type::Char, Type::Int2),
            (Type::Int2, Type::Char),
        ] {
            assert_eq!(cast(Value::Null, source, target).unwrap_err().code, "42846");
        }
        assert_eq!(
            cast(Value::Integer(-1), Type::Int2, Type::Oid).unwrap(),
            Value::Integer(u32::MAX as i64)
        );
        assert_eq!(
            cast(Value::Integer(-1), Type::Int2, Type::Regproc).unwrap(),
            Value::Procedure(u32::MAX)
        );
    }

    #[test]
    fn radix_separators_and_ascii_space_follow_integer_input_rules() {
        for (spelling, expected) in [
            ("0x_7f", 127),
            ("-0X80", -128),
            ("0o_17", 15),
            ("0b_10", 2),
            ("1_000", 1000),
            ("01", 1),
            (" +42\u{b}\t\r\n", 42),
            ("-0", 0),
        ] {
            for ty in [Type::Int2, Type::Int4, Type::Int8] {
                assert_eq!(input(spelling, ty).unwrap(), expected, "{spelling}");
            }
        }
        for spelling in [
            "", " ", "+", "_1", "1_", "1__2", "0x", "0x_", "0x__1", "0o8", "0b2", "1 2", "\u{a0}1",
            "1\u{a0}",
        ] {
            assert_eq!(
                input(spelling, Type::Int4).unwrap_err().code,
                "22P02",
                "{spelling}"
            );
        }
    }

    #[test]
    fn signed_bounds_and_error_precedence_match_postgresql() {
        for (ty, min, max) in [
            (Type::Int2, i16::MIN as i64, i16::MAX as i64),
            (Type::Int4, i32::MIN as i64, i32::MAX as i64),
            (Type::Int8, i64::MIN, i64::MAX),
        ] {
            assert_eq!(input(&min.to_string(), ty).unwrap(), min);
            assert_eq!(input(&max.to_string(), ty).unwrap(), max);
            assert_eq!(
                input(&(max as i128 + 1).to_string(), ty).unwrap_err().code,
                "22003"
            );
            assert_eq!(
                input(&(min as i128 - 1).to_string(), ty).unwrap_err().code,
                "22003"
            );
            assert_eq!(
                input(&format!("{}x", max as i128 + 1), ty)
                    .unwrap_err()
                    .code,
                "22P02"
            );
            assert_eq!(
                input(&format!("{}0x", max as i128 + 1), ty)
                    .unwrap_err()
                    .code,
                "22003"
            );
        }
        assert_eq!(input("-0x8000000000000000", Type::Int8).unwrap(), i64::MIN);
        assert_eq!(
            input("0x8000000000000000", Type::Int8).unwrap_err().code,
            "22003"
        );
    }
}
