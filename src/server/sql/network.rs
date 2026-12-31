use super::{
    bind::{Bound, Kind, coerce, coerce_mode},
    discovery::Kind::Cidr,
    inet::Inet,
    types::*,
};
pub const CIDR: Type = Type::Scalar(Cidr);
pub fn accepts(t: Type) -> bool {
    matches!(t, Type::Inet | CIDR)
}
fn invalid() -> SqlError {
    SqlError::new("42883", "invalid network operands")
}

pub fn as_inet(arg: Bound) -> Result<Bound> {
    if arg.ty == CIDR {
        if let Kind::Literal(Value::Scalar(Cidr, text)) = &arg.kind {
            return Ok(Bound {
                ty: Type::Inet,
                label: arg.label,
                kind: Kind::Literal(Value::Inet(super::inet::input(text)?)),
            });
        }
        return Ok(Bound {
            ty: Type::Inet,
            label: arg.label.clone(),
            kind: Kind::Network("inet".into(), vec![arg]),
        });
    }
    coerce(arg, Type::Inet)
}
pub fn call(name: &str, mut args: Vec<Bound>, pos: usize) -> Result<Bound> {
    let first = args.first().ok_or_else(invalid)?.ty;
    let ty = match (name, args.as_slice()) {
        ("text", [_]) => {
            let mut a = coerce_mode(args.remove(0), Type::Text, true)?;
            a.label = name.into();
            return Ok(a);
        }
        ("inet" | "cidr", [_]) if !accepts(first) => {
            let mut a = coerce_mode(
                args.remove(0),
                if name == "cidr" { CIDR } else { Type::Inet },
                true,
            )
            .map_err(|e| e.at(pos))?;
            a.label = name.into();
            return Ok(a);
        }
        ("inet" | "broadcast" | "netmask" | "hostmask" | "~", [_]) => Type::Inet,
        ("cidr" | "network", [_]) => CIDR,
        ("host" | "abbrev", [_]) => Type::Text,
        ("family", [_]) => Type::Int4,
        ("set_masklen", [_, _]) => {
            if first == CIDR {
                CIDR
            } else {
                Type::Inet
            }
        }
        ("inet_merge", [_, _]) => CIDR,
        ("inet_same_family", [_, _]) => Type::Bool,
        _ => return Err(invalid().at(pos)),
    };
    let args = args
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            if i == 1 && name == "set_masklen" {
                coerce(a, Type::Int4)
            } else if a.ty == CIDR {
                Ok(a)
            } else {
                as_inet(a)
            }
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        ty,
        label: if name == "~" { "?column?" } else { name }.into(),
        kind: Kind::Network(name.into(), args),
    })
}
fn address(v: &Value) -> Result<Inet> {
    match v {
        Value::Inet(a) => Ok(*a),
        Value::Scalar(Cidr, text) => super::inet::input(text),
        _ => Err(invalid()),
    }
}
fn cidr(ip: Inet) -> Value {
    Value::Scalar(Cidr, ip.network().output(true))
}
pub fn eval(name: &str, args: &[Value]) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let a = address(&args[0])?;
    let network = matches!(args[0], Value::Scalar(Cidr, _));
    Ok(match name {
        "~" => Value::Inet(a.complement()),
        "inet" => Value::Inet(a),
        "host" => Value::Text(a.host().output(false)),
        "family" => Value::Integer(if a.width() == 32 { 4 } else { 6 }),
        "abbrev" => Value::Text(if network { a.abbrev() } else { a.output(false) }),
        "broadcast" => Value::Inet(a.broadcast()),
        "network" | "cidr" => cidr(a),
        "netmask" | "hostmask" => Value::Inet(a.mask(name == "hostmask")),
        "set_masklen" => {
            let Value::Integer(n) = args[1] else {
                return Err(invalid());
            };
            let a = a.set(n)?;
            if network { cidr(a) } else { Value::Inet(a) }
        }
        "inet_merge" => cidr(a.merge(address(&args[1])?)?),
        "inet_same_family" => Value::Bool(a.same_family(address(&args[1])?)),
        _ => return Err(invalid()),
    })
}
pub fn bind(op: &str, a: Bound, b: Bound) -> Result<Bound> {
    let (a, b, ty) = match (op, a.ty, b.ty) {
        ("+" | "-", _, Type::Int2 | Type::Int4 | Type::Int8) => {
            (as_inet(a)?, coerce(b, Type::Int8)?, Type::Inet)
        }
        ("+", Type::Int2 | Type::Int4 | Type::Int8, _) => {
            (coerce(a, Type::Int8)?, as_inet(b)?, Type::Inet)
        }
        ("-", _, _) => (as_inet(a)?, as_inet(b)?, Type::Int8),
        ("&" | "|", _, _) => (as_inet(a)?, as_inet(b)?, Type::Inet),
        _ => (as_inet(a)?, as_inet(b)?, Type::Bool),
    };
    Ok(Bound {
        ty,
        label: "?column?".into(),
        kind: Kind::Binary(op.into(), Box::new(a), Box::new(b)),
    })
}
pub fn binary(op: &str, a: Value, b: Value) -> Result<Value> {
    Ok(match (a, b) {
        (Value::Null, _) | (_, Value::Null) => Value::Null,
        (Value::Integer(n), Value::Inet(ip)) => Value::Inet(ip.offset(i128::from(n))?),
        (Value::Inet(ip), Value::Integer(n)) => Value::Inet(ip.offset(if op == "-" {
            -i128::from(n)
        } else {
            i128::from(n)
        })?),
        (Value::Inet(a), Value::Inet(b)) => match op {
            "-" => Value::Integer(a.distance(b)?),
            "&" | "|" => Value::Inet(a.combine(b, op == "&")?),
            "<<" | "<<=" => {
                Value::Bool(a.contained_by(b) && (op == "<<=" || a.masklen() > b.masklen()))
            }
            ">>" | ">>=" => {
                Value::Bool(b.contained_by(a) && (op == ">>=" || b.masklen() > a.masklen()))
            }
            "&&" => Value::Bool(a.contained_by(b) || b.contained_by(a)),
            _ => return Err(invalid()),
        },
        _ => return Err(invalid()),
    })
}
