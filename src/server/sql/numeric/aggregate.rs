//! Exact moments of decimal inputs. The input and row bounds limit coefficient
//! width even when the square or running total exceeds the SQL output limit.
use super::*;
use num_bigint::{BigInt, Sign};

#[derive(PartialEq, Clone, Copy)]
pub(in crate::sql) enum Operation {
    Sum,
    Average,
    Dispersion { sample: bool, root: bool },
}

#[derive(Default)]
pub(in crate::sql) struct State {
    count: i64,
    coefficient_digits: usize,
    scale: u16,
    sum: BigInt,
    squares: BigInt,
    special: Option<Numeric>,
}

impl State {
    pub(in crate::sql) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + 64
            + (self.sum.bits() + self.squares.bits()).div_ceil(8) as usize
    }

    pub(in crate::sql) fn add(&mut self, op: Operation, input: Numeric) -> Result<()> {
        self.count += 1;
        let Finite(n) = &input.0 else {
            self.special = Some(match self.special.take() {
                Some(previous) => previous.combine(input, false)?,
                None => input,
            });
            return Ok(());
        };
        if self.special.is_some() {
            return Ok(());
        }
        let dispersion = matches!(op, Operation::Dispersion { .. });
        if n.scale > self.scale {
            let shift = BigInt::from(10u8).pow(u32::from(n.scale - self.scale));
            self.sum *= &shift;
            if dispersion {
                self.squares *= &shift * &shift;
            }
            self.scale = n.scale;
        }
        // Bound cumulative conversion work independently of the stored
        // state size. A compact exponent may expand for every input row.
        self.coefficient_digits += (n.point + i32::from(self.scale)) as usize;
        if self.coefficient_digits > 2_000_000 {
            return Err(SqlError::new(
                "54000",
                "aggregate coefficient limit exceeded",
            ));
        }
        let sign = if n.negative { Sign::Minus } else { Sign::Plus };
        let x = BigInt::from_biguint(sign, division::coefficient(n, self.scale));
        if dispersion {
            self.squares += &x * &x;
        }
        self.sum += x;
        Ok(())
    }

    pub(in crate::sql) fn finish(self, op: Operation) -> Result<Value> {
        let n = self.count;
        if n == 0 || n == 1 && matches!(op, Operation::Dispersion { sample: true, .. }) {
            return Ok(Value::Null);
        }
        if let Some(value) = self.special {
            return Ok(Value::Numeric(match op {
                Operation::Dispersion { .. } => Numeric(NaN),
                _ => value,
            }));
        }
        let result = match op {
            Operation::Sum | Operation::Average => {
                let (sign, magnitude) = self.sum.into_parts();
                if op == Operation::Sum {
                    Numeric::from_coefficient(magnitude, sign == Sign::Minus, self.scale)?
                } else {
                    Numeric::intermediate(magnitude, sign == Sign::Minus, self.scale)
                        .divide_integer(n)?
                }
            }
            Operation::Dispersion { sample, root } => {
                let numerator = self.squares * n - &self.sum * &self.sum;
                if numerator == BigInt::ZERO {
                    return input("0").map(Value::Numeric);
                }
                let denominator = n * (n - i64::from(sample));
                let variance =
                    Numeric::intermediate(numerator.into_parts().1, false, 2 * self.scale)
                        .divide_integer(denominator)?;
                // PostgreSQL takes the root of the rounded variance at that same scale.
                if root {
                    let Finite(number) = &variance.0 else {
                        unreachable!()
                    };
                    Numeric::root_at_scale(number, number.scale)?
                } else {
                    variance
                }
            }
        };
        Ok(Value::Numeric(result))
    }
}
