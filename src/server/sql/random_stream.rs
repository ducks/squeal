// Generator and seed conversion follow PostgreSQL 18.7 pg_prng.c.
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
use super::{
    float8::{Float8, render},
    numeric::Numeric,
    types::{Result, SqlError},
};
use std::sync::Mutex;

#[derive(Debug, Default)]
pub struct Stream(Mutex<Option<State>>);

#[derive(Debug)]
struct State(u64, u64);

impl State {
    fn from_seed(mut seed: u64) -> Self {
        // SplitMix64 maps two consecutive inputs to distinct state words.
        let mut expand = || {
            seed = seed.wrapping_add(0x9e3779b97f4a7c15);
            let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        };
        Self(expand(), expand())
    }

    fn next(&mut self) -> u64 {
        let output = self.0.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let mix = self.1 ^ self.0;
        self.1 = mix.rotate_left(37);
        self.0 = self.0.rotate_left(24) ^ mix ^ (mix << 16);
        output
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 12) as f64 / (1u64 << 52) as f64
    }

    fn bounded(&mut self, max: u64) -> u64 {
        if max == 0 {
            return 0;
        }
        loop {
            let draw = self.next() >> max.leading_zeros();
            if draw <= max {
                return draw;
            }
        }
    }
}

impl Stream {
    pub fn seed(&self, seed: f64) -> Result<()> {
        if !(-1.0..=1.0).contains(&seed) {
            let shown = render(Float8::new(seed), -9);
            return Err(SqlError::new(
                "22023",
                format!("setseed parameter {shown} is out of allowed range [-1,1]"),
            ));
        }
        let bits = (seed * ((1u64 << 52) - 1) as f64) as i64;
        *self.0.lock().expect("random stream") = Some(State::from_seed(bits as u64));
        Ok(())
    }

    fn draw<T>(&self, f: impl FnOnce(&mut State) -> T) -> Result<T> {
        let mut state = self.0.lock().expect("random stream");
        if state.is_none() {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes)
                .map_err(|_| SqlError::new("58000", "could not generate random bytes"))?;
            let bits = u128::from_ne_bytes(bytes).max(1);
            *state = Some(State(bits as u64, (bits >> 64) as u64));
        }
        Ok(f(state.as_mut().expect("initialized")))
    }

    pub fn uniform(&self) -> Result<f64> {
        self.draw(State::unit)
    }

    pub fn normal(&self) -> Result<f64> {
        self.draw(|state| {
            let radius = (-2.0 * (1.0 - state.unit()).ln()).sqrt();
            radius * (std::f64::consts::TAU * (1.0 - state.unit())).sin()
        })
    }

    pub fn integer(&self, min: i64, max: i64) -> Result<i64> {
        if min > max {
            return Err(SqlError::new(
                "22023",
                "lower bound must be less than or equal to upper bound",
            ));
        }
        self.draw(|state| min.wrapping_add_unsigned(state.bounded(max.abs_diff(min))))
    }

    pub fn numeric(&self, min: &Numeric, max: &Numeric) -> Result<Numeric> {
        self.draw(|state| Numeric::random(min, max, |upper| state.bounded(upper)))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::numeric::input;

    fn decimal(stream: &Stream, lo: &str, hi: &str) -> Result<String> {
        Ok(stream.numeric(&input(lo)?, &input(hi)?)?.output())
    }

    #[test]
    fn seeded_mixed_draws_match_postgres() -> Result<()> {
        // Reference sequences from PostgreSQL 18.7 with no intervening reseeds.
        let stream = Stream::default();
        for (seed, first, z, wide, narrow, values, last) in [
            (
                -0.376,
                0.5903815084173447,
                -1.2545367438168884,
                3768070217869521657,
                53,
                [
                    "9.000",
                    "0.35",
                    "0.0000000000000000002",
                    "0.0341971860586605877739",
                    "9302744900135912145521041615839333",
                    "-4710984252122734274103195745635205245701.975",
                ],
                0.7423234762779505,
            ),
            (
                0.59,
                0.6837304778845372,
                0.02679054032488528,
                1383121616946305734,
                35,
                [
                    "9.000",
                    "2.12",
                    "0.0000000000000000004",
                    "0.0652162269896598799654",
                    "-5811885272151761643666542001897608",
                    "-2205473584389016308396334666389211337174.251",
                ],
                0.33955960399981566,
            ),
        ] {
            stream.seed(seed)?;
            assert_eq!(stream.uniform()?, first);
            assert!((stream.normal()? - z).abs() < 1e-14);
            assert_eq!(stream.integer(i64::MIN, i64::MAX)?, wide);
            assert_eq!(stream.integer(17, 92)?, narrow);
            for ((lo, hi), expected) in [
                ("9.0", "9.000"),
                ("-1.12", "5.1"),
                ("1e-19", "6e-19"),
                ("-0.01", "1.1234567890123456789012"),
                ("-1e34", "1e34"),
                ("-1e40", "3.000"),
            ]
            .into_iter()
            .zip(values)
            {
                assert_eq!(decimal(&stream, lo, hi)?, expected);
            }
            assert_eq!(stream.uniform()?, last);
        }
        Ok(())
    }

    #[test]
    fn endpoints_and_invalid_inputs_preserve_state() -> Result<()> {
        let stream = Stream::default();
        for (seed, expected) in [
            (-1.0, 0.725656831544149),
            (0.0, 0.8702553105818676),
            (1.0, 0.3978842227698167),
        ] {
            stream.seed(seed)?;
            assert_eq!(stream.integer(-15, -15)?, -15);
            assert_eq!(stream.integer(99, 34).unwrap_err().code, "22023");
            for bad in [f64::NEG_INFINITY, f64::NAN, f64::INFINITY, -1.1, 1.1] {
                assert_eq!(stream.seed(bad).unwrap_err().code, "22023");
            }
            for (lo, hi, reason) in [
                ("NaN", "-Infinity", "lower bound cannot be NaN"),
                ("-Infinity", "0", "lower bound cannot be infinity"),
                ("0", "Infinity", "upper bound cannot be infinity"),
                ("0", "NaN", "upper bound cannot be NaN"),
                (
                    "0",
                    "-0.1",
                    "lower bound must be less than or equal to upper bound",
                ),
            ] {
                let error = decimal(&stream, lo, hi).unwrap_err();
                assert_eq!(error.code, "22023");
                assert_eq!(error.message, reason);
            }
            assert_eq!(stream.uniform()?, expected);
        }
        Ok(())
    }

    #[test]
    fn maximum_precision_range_and_inclusive_rounding() -> Result<()> {
        let stream = Stream::default();
        stream.seed(-0.25)?;
        let hi = input("9e131071")?;
        let lo = hi.clone().negate();
        let draw = stream.numeric(&lo, &hi)?;
        assert!(draw >= lo && draw <= hi);
        let mut endpoints = std::collections::BTreeSet::new();
        for _ in 0..100 {
            endpoints.insert(decimal(&stream, "0.2", "0.201")?);
        }
        assert_eq!(
            endpoints,
            std::collections::BTreeSet::from(["0.200".to_string(), "0.201".to_string()])
        );
        Ok(())
    }
}
