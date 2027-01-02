//! Whole-row LIST partition keys with bounded integer record input.
use super::*;
use crate::sql::regclass::quote;

pub(super) fn input(raw: &str, width: usize) -> Result<String> {
    let malformed = || SqlError::new("22P02", format!(r#"malformed record literal: "{raw}""#));
    let fields = raw
        .trim()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(malformed)?;
    let mut result = Vec::new();
    for field in fields.split(',') {
        if result.len() == width {
            return Err(malformed());
        }
        result.push(if field.is_empty() {
            String::new()
        } else {
            field
                .trim()
                .parse::<i32>()
                .map_err(|_| malformed())?
                .to_string()
        });
    }
    if result.len() != width {
        return Err(malformed());
    }
    Ok(format!("({})", result.join(",")))
}

pub(super) fn value(slots: &[usize], row: &[Value]) -> Result<String> {
    let fields = slots
        .iter()
        .map(|i| match row.get(*i) {
            Some(Value::Integer(n)) => Ok(n.to_string()),
            Some(Value::Null) => Ok(String::new()),
            _ => Err(limit("invalid row partition key")),
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("({})", fields.join(",")))
}

pub(super) fn expression(
    parent: &str,
    child: Option<&str>,
    whole: bool,
    fields: impl Iterator<Item = String>,
) -> String {
    let ty = quote(parent);
    if whole {
        if let Some(child) = child {
            format!("({}.*)::{ty}", quote(child))
        } else {
            format!("({ty}.*)")
        }
    } else {
        let expr = format!("ROW({})::{ty}", fields.collect::<Vec<_>>().join(", "));
        if child.is_some() {
            expr
        } else {
            format!("({expr})")
        }
    }
}

impl Catalog {
    pub(super) fn row_slots(&self, parent: &str, relation: &str) -> Result<Vec<usize>> {
        let invalid = || limit("invalid row partition metadata");
        let keys = self.range_keys.get(parent).ok_or_else(invalid)?;
        let root = self.tables.get(parent).ok_or_else(invalid)?;
        let table = self.tables.get(relation).ok_or_else(invalid)?;
        if !self.partitions.lists.contains(parent)
            || self.partitions.text_keys.contains_key(parent)
            || self.partitions.range_offsets.contains_key(parent)
            || self.partitions.divisors.contains_key(parent)
            || !keys.iter().eq(root.columns.iter().map(|c| &c.name))
        {
            return Err(invalid());
        }
        keys.iter()
            .map(|k| {
                table
                    .columns
                    .iter()
                    .position(|c| &c.name == k && c.ty == Type::Int4)
                    .ok_or_else(invalid)
            })
            .collect()
    }

    pub(super) fn row_child(&self, parent: &str, key: &str) -> Option<&String> {
        self.partitions
            .text_bounds
            .iter()
            .find_map(|(name, bounds)| {
                (self
                    .partitions
                    .children
                    .get(name)
                    .is_some_and(|(p, ..)| p == parent)
                    && bounds.iter().flatten().any(|b| b == key))
                .then_some(name)
            })
            .or_else(|| self.default_child(parent))
    }
}

pub(super) struct Scan {
    alias: String,
    leaf: Option<String>,
    predicate: String,
}
impl Scan {
    pub(super) fn explain(&self) -> Output {
        let mut lines = Vec::new();
        if let Some(leaf) = &self.leaf {
            explain::node(
                &mut lines,
                0,
                &format!("Seq Scan on {} {}", quote(leaf), quote(&self.alias)),
            );
            explain::detail(&mut lines, 0, "Filter", &self.predicate);
        } else {
            explain::node(&mut lines, 0, "Result");
            explain::detail(&mut lines, 0, "One-Time Filter", "false");
        }
        explain::output(lines)
    }
}

/// Convert composite equality into a null-safe row comparison and remove
/// sibling partitions from the same plan used by SELECT and EXPLAIN.
pub(super) fn prune(
    catalog: &Catalog,
    plans: &mut [SourcePlan<'_>],
    filter: &mut Option<Expr>,
) -> Result<Option<Scan>> {
    use crate::sql::parser::ExprKind::*;
    let [
        SourcePlan {
            kind: SourceKind::Inherited(parts),
            columns,
        },
    ] = plans
    else {
        return Ok(None);
    };
    let Some(Expr {
        kind: Binary(op, left, right),
        position,
    }) = filter
    else {
        return Ok(None);
    };
    if op != "=" {
        return Ok(None);
    }
    let Cast(raw, Type::Composite(id), ..) = &right.kind else {
        return Ok(None);
    };
    let Literal(Value::Text(text), Type::Unknown) = &raw.kind else {
        return Ok(None);
    };
    let Some((parent, _)) = catalog
        .enum_types()
        .base
        .row_types
        .iter()
        .find(|(_, (_, ty))| ty == id)
    else {
        return Ok(None);
    };
    if !catalog.partitions.row_keys.contains_key(parent) || parts.iter().any(|p| !matches!(catalog.partitions.children.get(&p.name),Some((owner,..)) if owner==parent)) {return Ok(None);}
    let Some(alias) = columns.first().and_then(|c| c.qualifier.clone()) else {
        return Ok(None);
    };
    let keys = &catalog.range_keys[parent];
    let lhs = match &left.kind {
        Cast(row, Type::Composite(ty), ..) if ty == id => {
            let Row(fields) = &row.kind else {
                return Ok(None);
            };
            if fields.len()!=keys.len() || fields.iter().zip(keys).any(|(f,k)|!matches!(&f.kind,Column(q,n) if n==k && q.as_ref().is_none_or(|q|q==&alias))) {return Ok(None);}
            format!(
                "ROW({})::{}",
                keys.iter().map(|k| quote(k)).collect::<Vec<_>>().join(", "),
                quote(parent)
            )
        }
        Column(None, n) if n == &alias => format!("({}.*)::{}", quote(&alias), quote(parent)),
        _ => return Ok(None),
    };
    let canonical = input(text, keys.len())?;
    let leaf = catalog.row_child(parent, &canonical).cloned();
    parts.retain(|p| Some(&p.name) == leaf.as_ref());
    let location = *position;
    let expr = |kind| Expr {
        kind,
        position: location,
    };
    left.kind = Row(keys
        .iter()
        .map(|k| expr(Column(Some(alias.clone()), k.clone())))
        .collect());
    right.kind = Row(canonical[1..canonical.len() - 1]
        .split(',')
        .map(|field| {
            let value = if field.is_empty() {
                Value::Null
            } else {
                Value::Integer(field.parse().expect("canonical int4"))
            };
            expr(Literal(value, Type::Int4))
        })
        .collect());
    *op = "is not distinct from".into();
    let predicate = format!("({lhs} = '{canonical}'::{})", quote(parent));
    Ok(Some(Scan {
        alias,
        leaf,
        predicate,
    }))
}
