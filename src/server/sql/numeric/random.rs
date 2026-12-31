// Decimal draw grouping follows PostgreSQL 18.7 random_var in numeric.c.
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
// Portions Copyright (c) 1994, Regents of the University of California
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS DOCUMENTATION,
// EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE POSSIBILITY OF
// SUCH DAMAGE.
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES, INCLUDING,
// BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE. THE SOFTWARE PROVIDED HEREUNDER IS ON AN "AS IS" BASIS,
// AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO PROVIDE MAINTENANCE,
// SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.
use super::*;
use std::fmt::Write;

fn bound(n: &Numeric, which: &str) -> Result<Number> {
    let Finite(value) = &n.0 else {
        let special = if n.is_nan() { "NaN" } else { "infinity" };
        return Err(SqlError::new(
            "22023",
            format!("{which} bound cannot be {special}"),
        ));
    };
    Ok(value.clone())
}

impl Numeric {
    pub(in crate::sql) fn random(
        min: &Self,
        max: &Self,
        mut draw: impl FnMut(u64) -> u64,
    ) -> Result<Self> {
        let mut lo = bound(min, "lower")?;
        let hi = bound(max, "upper")?;
        let span = Self::combine_finite(hi, lo.clone(), true);
        if span.negative {
            return Err(SqlError::new(
                "22023",
                "lower bound must be less than or equal to upper bound",
            ));
        }
        if span.digits.is_empty() {
            lo.scale = span.scale;
            return Ok(Self(Finite(lo)));
        }
        let offset = choose(span, &mut draw);
        let value = Self(Finite(Self::combine_finite(lo, offset, false)));
        if !value.valid() {
            return Err(numeric_overflow());
        }
        Ok(value)
    }
}

fn choose(span: Number, draw: &mut impl FnMut(u64) -> u64) -> Number {
    // Work in units of 10^-scale. Align four-digit groups at the decimal
    // point and draw the leading (at most four) groups as one integer.
    let scale = usize::from(span.scale);
    let len = (span.point + i32::from(span.scale)) as usize;
    let pad = scale.next_multiple_of(4) - scale;
    let suffix = ((len + pad).next_multiple_of(4).saturating_sub(16)).saturating_sub(pad);
    let prefix = len - suffix;
    let mut width = span.digits;
    width.extend(std::iter::repeat_n('0', len - width.len()));
    let max = width[..prefix].parse::<u64>().expect("at most 16 digits");
    let mut digits = String::with_capacity(len);
    loop {
        digits.clear();
        write!(digits, "{:0prefix$}", draw(max)).unwrap();
        // PostgreSQL consumes each full 16-digit batch in low-group-first order.
        while len - digits.len() >= 16 {
            let mut batch = draw(10u64.pow(16) - 1);
            for _ in 0..4 {
                write!(digits, "{:04}", batch % 10000).unwrap();
                batch /= 10000;
            }
        }
        while digits.len() < len {
            let n = (len - digits.len()).min(4);
            write!(digits, "{:0n$}", draw(10u64.pow(n as u32) - 1)).unwrap();
        }
        if digits <= width {
            break;
        }
    }
    let significant = digits.trim_start_matches('0');
    let point = if significant.is_empty() {
        0
    } else {
        significant.len() as i32 - scale as i32
    };
    Number {
        digits: significant.trim_end_matches('0').to_owned(),
        point,
        negative: false,
        scale: span.scale,
    }
}
