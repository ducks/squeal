# Bit string expressions

The parser accepts SQL substring and overlay syntax on bit strings. The binder
uses bit or varbit operands to choose bit operations and preserves result types.
Bitwise operations require equal widths. Shifts preserve width and reverse
direction for negative counts. Concatenation and overlay check the existing
1,048,576-bit limit before constructing their result.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/bit_regression.py`
and `python3 tests/discovery_bits.py`. The focused script checks 33 observations
against PostgreSQL 18.7 on each WAL layout, including post-restart expressions,
types, SQLSTATEs and defaults read through pg_get_expr. It also checks the
Squeal length limit. Text and bytea overloads of the new functions are outside
this change.

The unchanged bit.sql probe on this branch still needs SQL CAST syntax for
four shift expressions. With the CAST parser from the integer branch in a
scratch build, the only remaining difference is the psql description of
bit_defaults. Its policy query uses a nested ARRAY subquery. The column
defaults themselves compare successfully through the catalogs.
