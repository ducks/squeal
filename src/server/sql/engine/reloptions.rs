use super::*;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Storage {
    pub(super) main: Vec<String>,
    pub(super) toast: Vec<String>,
    pub(super) toast_oid: Option<u32>,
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
        "fillfactor" if !toast => {
            let n = value
                .parse::<f64>()
                .map_err(|_| error("integer"))?
                .round_ties_even();
            if !(10.0..=100.0).contains(&n) {
                return Err(outside("10", "100"));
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
    if !opts.toast.is_empty() && opts.toast_oid.is_none() {
        if t.columns.iter().any(|c| c.ty.size() == -1) {
            opts.toast_oid = Some(catalog.reserve_relation_oid()?);
        } else {
            opts.toast.clear();
        }
    }
    let t = catalog.tables.get_mut(name).unwrap();
    t.autovacuum_disabled = false;
    t.options = (!opts.main.is_empty() || opts.toast_oid.is_some()).then(|| Box::new(opts));
    catalog.class_catalog.take();
    Ok(())
}
