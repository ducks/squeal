//! Text codec for the pinned regression module's three-coordinate widget.
use super::*;

// widget_out uses six significant digits and C's general format.
fn coordinate(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string().to_ascii_lowercase();
    }
    let scientific = format!("{n:.5e}");
    let (digits, exp) = scientific.split_once('e').unwrap();
    let exp = exp.parse::<i32>().unwrap();
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    if !(-4..6).contains(&exp) {
        format!("{}e{exp:+03}", trim(digits))
    } else if exp == 5 {
        format!("{n:.0}")
    } else {
        trim(&format!("{n:.precision$}", precision = (5 - exp) as usize))
    }
}

pub(super) fn parse(text: &str) -> Result<String> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!(r#"invalid input syntax for type widget: "{text}""#),
        )
    };
    let body = text.trim().strip_prefix('(').ok_or_else(invalid)?;
    let mut parts = body.split(')').next().unwrap().split(',');
    let mut next = || {
        parts
            .next()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map(coordinate)
            .ok_or_else(invalid)
    };
    Ok(format!("({},{},{})", next()?, next()?, next()?))
}
