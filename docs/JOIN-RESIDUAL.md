# Residual comparisons on multi-table joins

Integer column inequalities can remain in WHERE while the existing
equality probes narrow candidates. The row and memory limits still apply.
Expressions with potentially failing arithmetic cannot use this shortcut.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/comma_joins.py && make lint`.
All 19 PostgreSQL 18.7 comparisons passed, including duplicate and null keys.
The three-table type_sanity routine check returns the expected empty result.
Catalog layout and core type casts remain open.
