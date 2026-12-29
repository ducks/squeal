# Numeric scalar functions

Decimal gcd and lcm operate on unsigned integer coefficients at the
larger input scale. Special operands yield NaN. Euclidean remainders
have a cumulative budget of 2^29 dividend bits per call, with SQLSTATE
54000 on exhaustion. Integer overloads keep their own overflow rules.

Factorial shares its product tree with operators declared using the
built-in function. PostgreSQL rejects negative arguments and arguments
above 32177. Representable results are also subject to the engine's
decimal limits. The numeric pg_lsn overload uses unsigned LSN rounding.
String literals use the type's hexadecimal input syntax.

## Evidence

Run from the repository root with the PostgreSQL 18.7 reference installed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_functions.py && python3 tests/integer_gcd_lcm.py && python3 tests/pg_lsn.py && python3 tests/create_operator.py'
```

81 numeric function comparisons, 50 gcd and lcm comparisons, 80 pg_lsn
observations under each storage layout and 41 operator checks matched
PostgreSQL. The new probes include both upstream decimal gcd and lcm
tables, seeded signed inputs, factorials through 1000, domain errors,
special values and unsigned LSN boundaries. The [integrated comparisons](NUMERIC-AGGREGATES.md)
also cover the maximum factorial length and LCM overflow. No whole-file pass is claimed.
