// Definition validation follows PostgreSQL 18.7 sequence.c:init_params.
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
// Portions Copyright (c) 1994, The Regents of the University of California
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS
// DOCUMENTATION, EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY
// AND FITNESS FOR A PARTICULAR PURPOSE. THE SOFTWARE PROVIDED HEREUNDER IS
// ON AN "AS IS" BASIS, AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO
// PROVIDE MAINTENANCE, SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.

use super::types::*;
pub mod call;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub last_value: i64,
    pub is_called: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub ty: Option<Type>,
    pub start: Option<i64>,
    pub increment: Option<i64>,
    pub min: Option<Option<i64>>,
    pub max: Option<Option<i64>>,
    pub cache: Option<i64>,
    pub cycle: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    ty: Type,
    start: i64,
    increment: i64,
    min: i64,
    max: i64,
    cache: i64,
    cycle: bool,
}

fn bounds(ty: Type) -> Result<(i64, i64)> {
    match ty {
        Type::Int2 => Ok((i16::MIN.into(), i16::MAX.into())),
        Type::Int4 => Ok((i32::MIN.into(), i32::MAX.into())),
        Type::Int8 => Ok((i64::MIN, i64::MAX)),
        _ => Err(SqlError::new(
            "22023",
            "sequence type must be smallint, integer, or bigint",
        )),
    }
}

impl Definition {
    pub fn initial_state(&self) -> State {
        State {
            last_value: self.start,
            is_called: false,
        }
    }

    pub fn valid_state(&self, state: &State) -> bool {
        state.last_value >= self.min && state.last_value <= self.max
    }

    pub fn next(&self, name: &str, state: State) -> Result<State> {
        let value = if !state.is_called {
            state.last_value
        } else {
            match state
                .last_value
                .checked_add(self.increment)
                .filter(|value| *value >= self.min && *value <= self.max)
            {
                Some(value) => value,
                None if self.cycle => {
                    if self.increment > 0 {
                        self.min
                    } else {
                        self.max
                    }
                }
                None => {
                    return Err(SqlError::new(
                        "2200H",
                        format!(
                            "nextval: reached {} value of sequence \"{name}\" ({})",
                            if self.increment > 0 {
                                "maximum"
                            } else {
                                "minimum"
                            },
                            if self.increment > 0 {
                                self.max
                            } else {
                                self.min
                            }
                        ),
                    ));
                }
            }
        };
        Ok(State {
            last_value: value,
            is_called: true,
        })
    }

    pub fn set(&self, name: &str, value: i64, called: bool) -> Result<State> {
        if value < self.min || value > self.max {
            return Err(SqlError::new(
                "22003",
                format!(
                    "setval: value {value} is out of bounds for sequence \"{name}\" ({}..{})",
                    self.min, self.max
                ),
            ));
        }
        Ok(State {
            last_value: value,
            is_called: called,
        })
    }
    pub fn new(options: Options) -> Result<Self> {
        let ty = options.ty.unwrap_or(Type::Int8);
        let (lower, upper) = bounds(ty)?;
        let increment = options.increment.unwrap_or(1);
        if increment == 0 {
            return Err(SqlError::new("22023", "INCREMENT must not be zero"));
        }
        let max = options
            .max
            .flatten()
            .unwrap_or(if increment > 0 { upper } else { -1 });
        if max < lower || max > upper {
            return Err(SqlError::new(
                "22023",
                format!(
                    "MAXVALUE ({max}) is out of range for sequence data type {}",
                    ty.display_name()
                ),
            ));
        }
        let min = options
            .min
            .flatten()
            .unwrap_or(if increment < 0 { lower } else { 1 });
        if min < lower || min > upper {
            return Err(SqlError::new(
                "22023",
                format!(
                    "MINVALUE ({min}) is out of range for sequence data type {}",
                    ty.display_name()
                ),
            ));
        }
        if min >= max {
            return Err(SqlError::new(
                "22023",
                format!("MINVALUE ({min}) must be less than MAXVALUE ({max})"),
            ));
        }
        let start = options
            .start
            .unwrap_or(if increment > 0 { min } else { max });
        if start < min {
            return Err(SqlError::new(
                "22023",
                format!("START value ({start}) cannot be less than MINVALUE ({min})"),
            ));
        }
        if start > max {
            return Err(SqlError::new(
                "22023",
                format!("START value ({start}) cannot be greater than MAXVALUE ({max})"),
            ));
        }
        let cache = options.cache.unwrap_or(1);
        if cache <= 0 {
            return Err(SqlError::new(
                "22023",
                format!("CACHE ({cache}) must be greater than zero"),
            ));
        }
        if cache != 1 {
            return Err(SqlError::new(
                "0A000",
                "sequence CACHE values other than 1 are not supported",
            ));
        }
        Ok(Self {
            ty,
            start,
            increment,
            min,
            max,
            cache,
            cycle: options.cycle.unwrap_or(false),
        })
    }

    pub fn options(&self) -> Options {
        Options {
            ty: Some(self.ty),
            start: Some(self.start),
            increment: Some(self.increment),
            min: Some(Some(self.min)),
            max: Some(Some(self.max)),
            cache: Some(self.cache),
            cycle: Some(self.cycle),
        }
    }
    pub fn valid(&self) -> bool {
        Self::new(self.options()).is_ok_and(|definition| definition == *self)
    }

    pub fn bytes(&self, name: &str) -> usize {
        std::mem::size_of::<Self>() + std::mem::size_of::<State>() + 2 * name.len() + 256
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, PreparedStatement, parser, run};

    #[test]
    fn sequence_defaults_follow_type_and_direction_without_value_state() {
        for (ty, low, high) in [
            (Type::Int2, i16::MIN as i64, i16::MAX as i64),
            (Type::Int4, i32::MIN as i64, i32::MAX as i64),
            (Type::Int8, i64::MIN, i64::MAX),
        ] {
            let ascending = Definition::new(Options {
                ty: Some(ty),
                ..Options::default()
            })
            .unwrap();
            assert_eq!(
                (
                    ascending.start,
                    ascending.min,
                    ascending.max,
                    ascending.increment
                ),
                (1, 1, high, 1)
            );
            let descending = Definition::new(Options {
                ty: Some(ty),
                increment: Some(-1),
                cycle: Some(true),
                ..Options::default()
            })
            .unwrap();
            assert_eq!(
                (
                    descending.start,
                    descending.min,
                    descending.max,
                    descending.increment
                ),
                (-1, low, -1, -1)
            );
            assert!(descending.cycle && descending.valid());
            let extreme = Definition::new(Options {
                ty: Some(ty),
                increment: Some(i64::MIN),
                ..Options::default()
            })
            .unwrap();
            assert!(extreme.valid());
        }
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE public.\"MiXeD\" CYCLE START WITH +4 MAXVALUE 9 AS smallint MINVALUE -2 INCREMENT BY 3 CACHE 1", &mut catalog).unwrap();
        let encoded = serde_json::to_value(&catalog).unwrap();
        assert_eq!(
            encoded["sequences"]["MiXeD"],
            serde_json::json!({"ty":"Int2", "start":4,"min":-2,"max":9,"increment":3,"cache":1,"cycle":true})
        );
        let recovered: Catalog = serde_json::from_value(encoded).unwrap();
        recovered.validate().unwrap();
    }

    #[test]
    fn sequence_validation_and_prepared_utility_are_real() {
        let mut catalog = Catalog::default();
        for (sql, code) in [
            ("CREATE SEQUENCE bad INCREMENT 0", "22023"),
            ("CREATE SEQUENCE bad AS smallint MAXVALUE 32768", "22023"),
            ("CREATE SEQUENCE bad AS smallint MINVALUE -32769", "22023"),
            ("CREATE SEQUENCE bad MINVALUE 4 MAXVALUE 4", "22023"),
            ("CREATE SEQUENCE bad START 0", "22023"),
            ("CREATE SEQUENCE bad MAXVALUE 3 START 4", "22023"),
            ("CREATE SEQUENCE bad CACHE 0", "22023"),
            ("CREATE SEQUENCE bad CACHE 2", "0A000"),
            ("CREATE SEQUENCE bad AS text", "22023"),
            ("CREATE SEQUENCE bad CYCLE NO CYCLE", "42601"),
            ("CREATE SEQUENCE bad OWNED BY NONE", "0A000"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code, "{sql}");
        }
        assert_eq!(
            serde_json::to_value(&catalog).unwrap()["sequences"],
            serde_json::json!({})
        );
        let statement = parser::parse("CREATE SEQUENCE prepared_seq AS integer").unwrap();
        PreparedStatement::utility(statement.clone(), &[]).unwrap();
        super::super::engine::execute(statement, &mut catalog).unwrap();
        catalog.validate().unwrap();
        let mut encoded = serde_json::to_value(&catalog).unwrap();
        encoded["sequences"]["prepared_seq"]["ty"] = serde_json::json!("Unknown");
        let invalid: Catalog = serde_json::from_value(encoded).unwrap();
        assert_eq!(
            invalid.validate().unwrap_err().message,
            "invalid stored sequence definition"
        );
        let legacy: Catalog = serde_json::from_value(serde_json::json!({"tables":{}})).unwrap();
        legacy.validate().unwrap();
    }

    #[test]
    fn sequences_share_relation_namespace_and_capacity() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE shared (id int)", &mut catalog).unwrap();
        assert_eq!(
            run("CREATE SEQUENCE shared", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42P07"
        );
        assert_eq!(
            run("DROP SEQUENCE shared", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42809"
        );
        run("CREATE SEQUENCE numbered", &mut catalog).unwrap();
        assert_eq!(
            run("CREATE TABLE numbered (id int)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42P07"
        );
        assert_eq!(
            run("DROP TABLE numbered", &mut catalog).err().unwrap().code,
            "42809"
        );
        assert_eq!(
            run("SELECT * FROM numbered", &mut catalog)
                .err()
                .unwrap()
                .code,
            "0A000"
        );
        for n in 0..1022 {
            run(&format!("CREATE SEQUENCE seq_{n}"), &mut catalog).unwrap();
        }
        catalog.validate().unwrap();
        assert_eq!(
            run("CREATE SEQUENCE too_many", &mut catalog)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        assert_eq!(
            run("CREATE TABLE too_many (v int)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        run("DROP SEQUENCE numbered", &mut catalog).unwrap();
        run("CREATE TABLE numbered (id int)", &mut catalog).unwrap();
        catalog.validate().unwrap();
    }
}
