# Double precision binary casts

A base type with the binary layout of bigint or double precision may use
immutable strict int8in and int8out. Binary casts preserve all 64 bits.
Unsupported layouts remain rejected. The parser now points to the unknown
type in LIKE. Shell notices use SQLSTATE 42809.

cargo build --bin squeal and python3 tests/double_casts.py matched 13
comparisons against PostgreSQL 18.7 including signed zero, subnormals,
a NaN payload, and shell notices.
