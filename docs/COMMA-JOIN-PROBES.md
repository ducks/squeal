# Comma join probes

For conjunctions of integer equalities the planner can now construct a
source-order join chain. It filters an integer literal on the left input
before considering a cross product and probes up to two equality keys per
step. A literal IN list over an internal char column can remain as an
additional join condition. Every retained tuple gets a full recheck.

Run `cargo build --bin squeal && python3 tests/comma_joins.py` to compare 13
observations with PostgreSQL 18.7. General join reordering remains unsupported.
