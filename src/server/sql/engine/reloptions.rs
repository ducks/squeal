use super::*;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Storage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) method: Option<u32>,
    pub(super) main: Vec<String>,
    pub(super) toast: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) external: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) plain: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) main_slots: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) pglz: Vec<usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) base_modifiers: BTreeMap<usize, i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) clustered: Option<Box<str>>,
    pub(super) toast_oid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) toast_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) toast_node: Option<u32>,
}

impl Storage {
    pub(super) fn fillfactor(&self) -> usize {
        self.main
            .iter()
            .find_map(|v| integer_option(v.strip_prefix("fillfactor=")?))
            .filter(|n| (10..=100).contains(n))
            .unwrap_or(100) as usize
    }
    pub(super) fn target(&self) -> usize {
        self.main
            .iter()
            .find_map(|v| integer_option(v.strip_prefix("toast_tuple_target=")?))
            .map_or(super::toast::THRESHOLD, |n| n as usize)
    }
}

pub(super) fn array(values: &[String]) -> Value {
    use crate::sql::array::{Array, Dimension, Element};
    if values.is_empty() {
        return Value::Null;
    }
    Value::Array(Box::new(Array {
        element: Element::Text,
        dimensions: vec![Dimension {
            length: values.len(),
            lower: 1,
        }],
        values: values.iter().cloned().map(Value::Text).collect(),
    }))
}

fn invalid(msg: String) -> SqlError {
    SqlError::new("22023", msg)
}

// PostgreSQL integer options accept decimal fractions rounded to nearest
// even, plus base-prefixed integers. Keep the original spelling in pg_class.
fn integer_option(value: &str) -> Option<i32> {
    let value = value.trim_ascii();
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    let sign = if value.starts_with('-') { -1 } else { 1 };
    let integer = if let Some(hex) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        i64::from_str_radix(hex, 16).ok()?.checked_mul(sign)?
    } else if digits.starts_with('0') && !digits.contains(['.', 'e', 'E']) {
        i64::from_str_radix(digits, 8).ok()?.checked_mul(sign)?
    } else {
        let n = value.parse::<f64>().ok()?;
        let mantissa = digits.split(['e', 'E']).next()?;
        let underflows = n == 0.0 && mantissa.bytes().any(|b| matches!(b, b'1'..=b'9'));
        if !n.is_finite() || n.is_subnormal() || underflows {
            return None;
        }
        n.round_ties_even() as i64
    };
    i32::try_from(integer).ok()
}

fn check(key: &str, value: &str, toast: bool) -> Result<()> {
    let error = |kind: &str| {
        invalid(format!(
            "invalid value for {kind} option \"{key}\": {value}"
        ))
    };
    let outside = |a: &str, b: &str| {
        invalid(format!("value {value} out of bounds for option \"{key}\""))
            .detail(format!("Valid values are between \"{a}\" and \"{b}\"."))
    };
    match key {
        "autovacuum_enabled" | "vacuum_truncate" => {
            if !matches!(
                value.to_ascii_lowercase().as_str(),
                "true" | "false" | "on" | "off" | "0" | "1" | "yes" | "no"
            ) {
                return Err(error("boolean"));
            }
        }
        "toast_tuple_target" if !toast => {
            let n = integer_option(value).ok_or_else(|| error("integer"))?;
            if !(128..=8160).contains(&n) {
                return Err(outside("128", "8160"));
            }
        }
        "fillfactor" | "parallel_workers" if !toast => {
            let n = integer_option(value).ok_or_else(|| error("integer"))?;
            let (min, max) = if key == "parallel_workers" {
                (0, 1024)
            } else {
                (10, 100)
            };
            if !(min..=max).contains(&n) {
                return Err(outside(&min.to_string(), &max.to_string()));
            }
        }
        "autovacuum_vacuum_cost_delay" | "autovacuum_analyze_scale_factor"
            if !toast || key == "autovacuum_vacuum_cost_delay" =>
        {
            let n = value.parse::<f64>().map_err(|_| error("floating point"))?;
            let min = if key == "autovacuum_vacuum_cost_delay" {
                -1.0
            } else {
                0.0
            };
            if !(min..=100.0).contains(&n) {
                return Err(outside(&format!("{min:.6}"), "100.000000"));
            }
        }
        _ => return Err(invalid(format!("unrecognized parameter \"{key}\""))),
    }
    Ok(())
}

pub(super) fn apply(
    catalog: &mut Catalog,
    name: &str,
    changes: Vec<(String, String)>,
    reset: bool,
) -> Result<()> {
    if !reset && catalog.partitioned(name) {
        return Err(SqlError::new(
            "42809",
            "cannot specify storage parameters for a partitioned table",
        )
        .hint("Specify storage parameters for its leaf partitions instead."));
    }
    let t = catalog
        .tables
        .get(name)
        .ok_or_else(|| limit("missing relation for storage options"))?;
    let mut opts = t.options.as_deref().cloned().unwrap_or_default();
    if t.autovacuum_disabled {
        opts.main.push("autovacuum_enabled=false".into());
    }
    let mut seen = BTreeSet::new();
    for (setting, v) in &changes {
        let (key, list, toast) = if let Some(key) = setting.strip_prefix("toast.") {
            (key, &mut opts.toast, true)
        } else {
            (setting.as_str(), &mut opts.main, false)
        };
        if !reset && !seen.insert(setting) {
            return Err(invalid(format!(
                "parameter \"{key}\" specified more than once"
            )));
        }
        list.retain(|s| s.split_once('=').is_none_or(|(n, _)| n != key));
        if !reset {
            check(key, v, toast)?;
            list.push(format!("{key}={v}"));
        }
    }
    // Storage options cannot create an overflow relation on an ineligible heap.
    if opts.toast_oid.is_none() {
        opts.toast.clear();
    }
    let t = catalog.tables.get_mut(name).unwrap();
    if t.heap.is_none()
        && !t.rows.is_empty()
        && t.options.as_deref().map_or(100, Storage::fillfactor) != opts.fillfactor()
    {
        t.heap = Some(Box::new(t.layout().into_owned()));
    }
    t.autovacuum_disabled = false;
    t.options = (!opts.main.is_empty()
        || !opts.pglz.is_empty()
        || opts.toast_oid.is_some()
        || opts.clustered.is_some())
    .then(|| Box::new(opts));
    catalog.class_catalog.take();
    Ok(())
}

// Direct catalog DML can carry stale option names. Store them opaquely
// so RESET can remove parameters unknown to this server.
pub(super) fn replace(
    catalog: &mut Catalog,
    (value, predicate): (Expr, Expr),
    context: EvaluationContext,
) -> Result<Output> {
    if !catalog.effective_role(context.role_oid)?.1 {
        return Err(SqlError::new(
            "42501",
            "permission denied for table pg_class",
        ));
    }
    let classes = system_catalogs::classes(catalog);
    let relations = catalog.relation_names();
    let context = context.with_relations(&relations);
    let mut inputs = [vec![predicate]];
    crate::sql::regclass::resolve_rows(&mut inputs, &relations, context.search_path)?;
    let predicate = inputs[0].pop().unwrap();
    let bound = bind::boolean_expr(bind::bind_with_context(
        &predicate,
        &classes.columns,
        context.into(),
    )?)?;
    let assignment = bind::bind_with_context(&value, &[], context.into())?;
    let input = match bind::evaluate(&assignment, &[], &[], context)? {
        Value::Text(s) => {
            crate::sql::array::input(&s, crate::sql::array::Element::Text, false, context)?.values
        }
        Value::Array(a) if a.element == crate::sql::array::Element::Text => a.values,
        Value::Null => vec![],
        _ => return Err(SqlError::new("42804", "reloptions requires a text array")),
    };
    if input.len() > 64 {
        return Err(limit("too many relation options"));
    }
    let values = input
        .into_iter()
        .map(|v| match v {
            Value::Text(s) if s.len() <= 1100 && s.contains('=') => Ok(s),
            _ => Err(invalid("invalid relation option".to_owned())),
        })
        .collect::<Result<Vec<_>>>()?;
    let mut staged = catalog.clone();
    let mut count = 0;
    for row in &classes.rows {
        if bind::evaluate(&bound, row, &[], context)? != Value::Bool(true) {
            continue;
        }
        let Value::Text(name) = &row[1] else {
            unreachable!()
        };
        let Some(t) = staged
            .tables
            .get_mut(name)
            .filter(|_| row[3] == Value::Byte(b'r') && row[2] == Value::Integer(2200))
        else {
            return Err(SqlError::new(
                "0A000",
                "catalog updates require ordinary public tables",
            ));
        };
        t.autovacuum_disabled = false;
        if t.heap.is_none() && !t.rows.is_empty() {
            t.heap = Some(Box::new(t.layout().into_owned()));
        }
        let options = t.options.get_or_insert_with(Default::default);
        options.main.clone_from(&values);
        count += 1;
    }
    staged.class_catalog.take();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command(format!("UPDATE {count}")))
}

impl Catalog {
    pub(in crate::sql) fn table_method(&self, name: &str) -> Result<u32> {
        if let Some(method) = self.methods.get(name) {
            if method.heap() {
                return Ok(method.oid);
            }
            return Err(SqlError::new(
                "55000",
                format!("access method \"{name}\" is not of type TABLE"),
            ));
        }
        if let Some(&(id, _, _, kind)) = crate::sql::type_metadata::ACCESS_METHODS
            .iter()
            .find(|m| m.1 == name)
        {
            if kind == b't' {
                return Ok(id);
            }
            return Err(SqlError::new(
                "55000",
                format!("access method \"{name}\" is not of type TABLE"),
            ));
        }
        Err(SqlError::new(
            "42704",
            format!("access method \"{name}\" does not exist"),
        ))
    }
}
