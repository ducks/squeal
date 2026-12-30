# Base type equality operators

The operator registry accepts linked equality and inequality routines
for a pair of matching user base types. Unqualified calls use the public
search path and resolve exact types or unknown literals. Ordinary
comparisons keep their built-in operators. The catalog stores eqsel and
eqjoinsel references, without using them to estimate selectivity.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/base_operators.py && python3 tests/create_operator.py && python3 tests/operator_links.py && make lint`.
Each storage layout matched PostgreSQL on 29 observations including
restart, DROP with rollback, null arguments, and unrelated integer and
text comparisons. All 41 existing operator checks and 14 operator link
checks matched. Cross-type equality overloads and list membership remain
outside this slice.
