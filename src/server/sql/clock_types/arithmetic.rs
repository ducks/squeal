use super::*;

fn range_error() -> SqlError {
    SqlError::new("22008", "interval out of range")
}

fn validate(v: &Interval) -> Result<()> {
    let months = i32::try_from(v.months).map_err(|_| range_error())?;
    let days = i32::try_from(v.days).map_err(|_| range_error())?;
    let micros = i64::try_from(v.micros).map_err(|_| range_error())?;
    if matches!(
        (months, days, micros),
        (i32::MIN, i32::MIN, i64::MIN) | (i32::MAX, i32::MAX, i64::MAX)
    ) {
        return Err(range_error());
    }
    Ok(())
}

fn finite(v: Interval) -> Result<Value> {
    validate(&v)?;
    Ok(Value::Scalar(Kind::Interval, v.postgres()))
}

pub(in super::super) fn make_interval(
    [years, months, weeks, days, hours, mins]: [i64; 6],
    secs: f64,
) -> Result<Value> {
    if !secs.is_finite() {
        return Err(range_error());
    }
    let micros = (secs * SECOND as f64).round_ties_even();
    if !micros.is_finite() {
        return Err(SqlError::new("22003", "value out of range: overflow"));
    }
    let seconds = i64::try_from(micros as i128).map_err(|_| range_error())?;
    let years = i32::try_from(years * 12).map_err(|_| range_error())?;
    let weeks = i32::try_from(weeks * 7).map_err(|_| range_error())?;
    finite(Interval {
        months: i128::from(years) + i128::from(months),
        days: i128::from(weeks) + i128::from(days),
        micros: i128::from(hours) * HOUR + i128::from(mins) * MINUTE + i128::from(seconds),
    })
}

fn infinite(negative: bool) -> Value {
    Value::Scalar(
        Kind::Interval,
        if negative { "-infinity" } else { "infinity" }.into(),
    )
}

pub(in super::super) fn negate(text: &str) -> Result<Value> {
    if text.ends_with("infinity") {
        return Ok(infinite(!text.starts_with('-')));
    }
    let i = Interval::read(text)?;
    finite(Interval {
        months: -i.months,
        days: -i.days,
        micros: -i.micros,
    })
}

fn combine(a: &str, b: &str, subtract: bool) -> Result<Value> {
    let right_negative = b.starts_with('-') ^ subtract;
    if a.ends_with("infinity") {
        if b.ends_with("infinity") && a.starts_with('-') != right_negative {
            return Err(range_error());
        }
        return Ok(infinite(a.starts_with('-')));
    }
    if b.ends_with("infinity") {
        return Ok(infinite(right_negative));
    }
    let left = Interval::read(a)?;
    let right = Interval::read(b)?;
    let sign = if subtract { -1 } else { 1 };
    finite(Interval {
        months: left.months + sign * right.months,
        days: left.days + sign * right.days,
        micros: left.micros + sign * right.micros,
    })
}

fn scale(text: &str, factor: f64, divide: bool) -> Result<Value> {
    if divide && factor == 0.0 {
        return Err(SqlError::new("22012", "division by zero"));
    }
    if factor.is_nan() {
        return Err(range_error());
    }
    if text.ends_with("infinity") {
        if factor == 0.0 || (divide && factor.is_infinite()) {
            return Err(range_error());
        }
        return Ok(infinite(text.starts_with('-') ^ (factor < 0.0)));
    }
    if !divide && factor.is_infinite() {
        let total = comparison_micros(text)?;
        if total == 0 {
            return Err(range_error());
        }
        return Ok(infinite((total < 0) ^ (factor < 0.0)));
    }

    let input = Interval::read(text)?;
    let apply = |n: i128| {
        if divide {
            n as f64 / factor
        } else {
            n as f64 * factor
        }
    };
    let months = apply(input.months);
    let days = apply(input.days);
    let fits = |x: f64| (i32::MIN as f64..i32::MAX as f64 + 1.0).contains(&x);
    if !fits(months) || !fits(days) {
        return Err(range_error());
    }

    // Calendar remainders cascade down. Elapsed time never carries back
    // into days because a calendar day may differ from 24 hours.
    let round = |x: f64| (x * 1e6).round_ties_even() / 1e6;
    let extra_days = round(months.fract() * 30.0);
    let seconds = round((days.fract() + extra_days - extra_days.trunc()) * 86400.0);
    let carry = (seconds / 86400.0).trunc();
    let micros = (apply(input.micros) + (seconds - carry * 86400.0) * 1e6).round_ties_even();
    if !micros.is_finite() {
        return Err(range_error());
    }
    finite(Interval {
        months: months as i128,
        days: days as i128 + carry as i128 + extra_days as i128,
        micros: micros as i128,
    })
}

pub(in super::super) fn binary(op: &str, left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Scalar(Kind::Interval, a), Value::Scalar(Kind::Interval, b)) => {
            combine(&a, &b, op == "-")
        }
        (Value::Scalar(Kind::Interval, text), Value::Float8(f))
        | (Value::Float8(f), Value::Scalar(Kind::Interval, text)) => {
            scale(&text, f.get(), op == "/")
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid interval arithmetic operands",
        )),
    }
}

#[derive(Default)]
pub(in super::super) struct IntervalAggregate {
    sum: Interval,
    count: usize,
    positive: bool,
    negative: bool,
}

impl IntervalAggregate {
    pub(in super::super) fn add(&mut self, text: &str) -> Result<()> {
        match text {
            "infinity" => self.positive = true,
            "-infinity" => self.negative = true,
            _ => {
                let input = Interval::read(text)?;
                self.sum.months += input.months;
                self.sum.days += input.days;
                self.sum.micros += input.micros;
                validate(&self.sum)?;
                self.count += 1;
            }
        }
        Ok(())
    }

    pub(in super::super) fn finish(self, average: bool) -> Result<Value> {
        match (self.positive, self.negative) {
            (true, true) => Err(range_error()),
            (true, false) => Ok(infinite(false)),
            (false, true) => Ok(infinite(true)),
            _ if self.count == 0 => Ok(Value::Null),
            _ if average => scale(&self.sum.postgres(), self.count as f64, true),
            _ => finite(self.sum),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Justify {
    Hours,
    Days,
    Interval,
}

impl Justify {
    pub(in super::super) fn apply(self, input: Value) -> Result<Value> {
        let Value::Scalar(Kind::Interval, ref text) = input else {
            return Ok(Value::Null);
        };
        if text.ends_with("infinity") {
            return Ok(input);
        }
        let mut span = Interval::read(text)?;
        // Wide intermediates avoid overflowing the day field before it
        // can be carried into months by the combined operation.
        if self != Self::Days {
            span.days += span.micros / DAY;
            span.micros %= DAY;
            if self == Self::Hours {
                i32::try_from(span.days).map_err(|_| range_error())?;
            }
        }
        if self != Self::Hours {
            span.months += span.days / 30;
            span.days %= 30;
            i32::try_from(span.months).map_err(|_| range_error())?;
            let lower_sign = if span.days == 0 && self == Self::Interval {
                span.micros.signum()
            } else {
                span.days.signum()
            };
            if span.months.signum() * lower_sign < 0 {
                let borrow = span.months.signum();
                span.months -= borrow;
                span.days += borrow * 30;
            }
        }
        if self != Self::Days && span.days.signum() * span.micros.signum() < 0 {
            let borrow = span.days.signum();
            span.days -= borrow;
            span.micros += borrow * DAY;
        }
        finite(span)
    }
}
