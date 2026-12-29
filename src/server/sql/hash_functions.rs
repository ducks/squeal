use super::{
    bind::{self, Bound, Kind},
    discovery::Kind as K,
    engine::hash_partition::lookup,
    types::*,
};

fn unsupported() -> SqlError {
    SqlError::new("42883", "unsupported hash input type")
}
pub(super) fn target(name: &str) -> Option<(Type, bool)> {
    let (base, extended) = if let Some(n) = name.strip_suffix("extended") {
        (n.strip_suffix('_').unwrap_or(n), true)
    } else {
        (name, false)
    };
    let ty = match base {
        "hashint2" => Type::Int2,
        "hashint4" => Type::Int4,
        "hashint8" => Type::Int8,
        "hashoid" => Type::Oid,
        "hashfloat4" => Type::Float4,
        "hashfloat8" => Type::Float8,
        "hashchar" => Type::Char,
        "hashtext" | "hashbpchar" => Type::Text,
        "hashname" => Type::Name,
        "hashoidvector" => Type::Scalar(K::OidVector),
        "hashmacaddr" => Type::Scalar(K::Macaddr),
        "hashmacaddr8" => Type::Scalar(K::Macaddr8),
        "hashinet" => Type::Inet,
        "hash_numeric" => Type::Numeric,
        "hash_multirange" => Type::Int4MultiRange,
        "hash_aclitem" => Type::AclItem,
        "hash_range" => Type::Int4Range,
        "hash_record" => Type::Record,
        "jsonb_hash" => Type::Jsonb,
        "hash_array" => Type::AnyArray,
        "hashenum" => Type::AnyEnum,
        "time_hash" => Type::Scalar(K::Time),
        "timetz_hash" => Type::Timetz(None),
        "interval_hash" => Type::Scalar(K::Interval),
        "timestamp_hash" => Type::Timestamp(None),
        "uuid_hash" => Type::Uuid,
        "pg_lsn_hash" => Type::PgLsn,
        _ => return None,
    };
    if extended && base.contains('_') != name.ends_with("_extended") {
        return None;
    }
    Some((ty, extended))
}
pub(super) fn bind_call(
    name: &str,
    mut args: Vec<Bound>,
    (ty, extended): (Type, bool),
) -> Result<Bound> {
    if args.len() != 1 + usize::from(extended) {
        return Err(unsupported());
    }
    let seed = if extended {
        Some(bind::coerce(args.pop().unwrap(), Type::Int8)?)
    } else {
        None
    };
    let arg = args.pop().unwrap();
    let arg = match (ty, arg.ty) {
        (Type::AnyEnum, Type::Enum(_)) | (Type::Record, Type::Record | Type::Composite(_)) => arg,
        (Type::AnyArray, Type::Array(e)) => {
            if e.ty() != Type::Int4 {
                return Err(SqlError::new(
                    "42883",
                    format!(
                        "could not identify {} hash function for type {}",
                        if extended { "an extended" } else { "a" },
                        e.ty().display_name()
                    ),
                ));
            }
            arg
        }
        (Type::AnyArray | Type::AnyEnum, _) => return Err(unsupported()),
        (Type::Oid, Type::Int4) | (Type::Name, Type::Text) => bind::coerce_mode(arg, ty, true)?,
        _ => bind::coerce(arg, ty)?,
    };
    let args = std::iter::once(arg).chain(seed).collect();
    Ok(Bound {
        ty: if extended { Type::Int8 } else { Type::Int4 },
        label: name.into(),
        kind: Kind::HashValue(name.starts_with("hashbpchar"), args),
    })
}
pub(super) fn rotate(v: u64) -> u64 {
    (v << 1 & 0xfffffffefffffffe) | (v >> 31 & 0x100000001)
}
pub(super) fn int(n: i64, seed: u64) -> u64 {
    let hi = (n >> 32) as u32;
    lookup(
        &((n as u32) ^ if n >= 0 { hi } else { !hi }).to_le_bytes(),
        seed,
    )
}
fn float(x: f64, seed: u64) -> u64 {
    if x == 0.0 {
        seed
    } else {
        lookup(&if x.is_nan() { f64::NAN } else { x }.to_le_bytes(), seed)
    }
}
pub(super) fn numeric(n: &super::numeric::Numeric, seed: u64) -> u64 {
    let mut bytes = n.binary();
    if n.is_nan() || n.is_infinite() {
        return seed;
    }
    if bytes.len() == 8 {
        return seed.wrapping_sub(1);
    }
    let weight = i16::from_be_bytes([bytes[2], bytes[3]]);
    for pair in bytes[8..].chunks_exact_mut(2) {
        pair.swap(0, 1)
    }
    lookup(&bytes[8..], seed) ^ weight as u64
}
pub(super) fn evaluate(
    trim: bool,
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    let arg = bind::evaluate(&args[0], row, params, ctx)?;
    let seed = if let Some(s) = args.get(1) {
        match bind::evaluate(s, row, params, ctx)? {
            Value::Integer(n) => n as u64,
            Value::Null => return Ok(Value::Null),
            _ => return Err(unsupported()),
        }
    } else {
        0
    };
    let hash = match arg {
        Value::Null => return Ok(Value::Null),
        Value::Integer(i) | Value::Timestamp(i) => int(i, seed),
        Value::PgLsn(i) => int(i as i64, seed),
        Value::Byte(i) => int(i as i8 as i64, seed),
        Value::Text(s) if args[0].ty == Type::AclItem => acl(&s, seed, ctx)?,
        Value::Text(s) if args[0].ty == Type::Int4MultiRange => {
            super::int4range::multi_hash(&s, seed)?
        }
        Value::Text(s) => lookup(
            if trim { s.trim_end_matches(' ') } else { &s }.as_bytes(),
            seed,
        ),
        Value::Uuid(id) => lookup(&id.binary(), seed),
        Value::Inet(ip) => {
            let mut bytes = ip.binary();
            bytes.drain(2..4);
            lookup(&bytes, seed)
        }
        Value::Float4(f) => float(f.get().into(), seed),
        Value::Float8(f) => float(f.get(), seed),
        Value::Numeric(n) => numeric(&n, seed),
        Value::Timetz(t) => int(t.micros, seed) ^ int(-i64::from(t.east), seed),
        Value::Scalar(k @ (K::Time | K::Interval), s) => {
            int(super::clock_types::hash_micros(k, &s)?, seed)
        }
        Value::Scalar(K::Macaddr | K::Macaddr8, s) => {
            let bytes = s
                .split(':')
                .map(|p| u8::from_str_radix(p, 16).map_err(|_| unsupported()))
                .collect::<Result<Vec<_>>>()?;
            lookup(&bytes, seed)
        }
        Value::Scalar(K::OidVector, s) => {
            let mut bytes = Vec::new();
            for p in s.split_ascii_whitespace() {
                bytes.extend(p.parse::<u32>().map_err(|_| unsupported())?.to_le_bytes())
            }
            lookup(&bytes, seed)
        }
        Value::Jsonb(json) => json.hash(seed)?,
        Value::Int4Range(range) => range.hash(seed),
        Value::Record(record) => {
            let mut hash = 0u64;
            let mut i = 1;
            while let Some((ty, v)) = record.field(i) {
                let h = match (ty, v) {
                    (Type::Int4 | Type::Text, Value::Null) => 0,
                    (Type::Int4, Value::Integer(n)) => int(*n, seed),
                    (Type::Text, Value::Text(s)) => lookup(s.as_bytes(), seed),
                    _ => {
                        return Err(SqlError::new(
                            "42883",
                            format!(
                                "could not identify {} hash function for type {}",
                                if args.len() == 2 { "an extended" } else { "a" },
                                ty.display_name()
                            ),
                        ));
                    }
                };
                hash = hash.wrapping_mul(31).wrapping_add(h);
                i += 1;
            }
            hash
        }
        Value::Array(a) => {
            let mut hash = 1u64;
            for v in a.values {
                let h = match v {
                    Value::Null => 0,
                    Value::Integer(i) => int(i, seed),
                    _ => return Err(unsupported()),
                };
                hash = hash.wrapping_mul(31).wrapping_add(h)
            }
            hash
        }
        Value::Enum(e) => {
            let def = ctx
                .enums
                .and_then(|r| r.definition(e.oid))
                .ok_or_else(unsupported)?;
            let slot = def
                .labels
                .iter()
                .position(|v| v == &e.label)
                .ok_or_else(unsupported)?;
            let id = def.label_oids.get(slot).ok_or_else(unsupported)?;
            int(i64::from(*id), seed)
        }
        _ => return Err(unsupported()),
    };
    Ok(Value::Integer(if args.len() == 2 {
        hash as i64
    } else {
        hash as i32 as i64
    }))
}

fn acl(text: &str, seed: u64, context: EvaluationContext) -> Result<u64> {
    let (grantee, rest) = text.split_once('=').ok_or_else(unsupported)?;
    let (rights, grantor) = rest.split_once('/').ok_or_else(unsupported)?;
    let oid = |role: &str| -> Result<u32> {
        if role.is_empty() {
            return Ok(0);
        }
        let role = role.trim_matches('"').replace("\"\"", "\"");
        context
            .relations
            .and_then(|r| r.role_oids.get(&role))
            .copied()
            .ok_or_else(unsupported)
    };
    let mut mask = 0u32;
    for right in rights.chars().filter(|c| *c != '*') {
        mask |= 1 << "arwdDxtXUCTcsAm".find(right).ok_or_else(unsupported)?;
    }
    let sum = oid(grantee)?.wrapping_add(oid(grantor)?).wrapping_add(mask);
    Ok(if seed == 0 {
        sum.into()
    } else {
        lookup(&sum.to_le_bytes(), seed)
    })
}
