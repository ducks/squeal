# Prepared grouping

Session-local SELECT plans are analyzed against local identities and rebound
before execution. A primary key change may remove an inferred grouping dependency.
The error has no position in the EXECUTE command. Multiplication binds over
aggregate outputs using the regular arithmetic rules.

cargo build --bin squeal and python3 tests/group_plans.py passed 12 comparisons
against PostgreSQL 18.7. These include populated left joins, numeric totals and
repeated execution around key changes. Temporary prepared writes and EXECUTE
INTO on local plans are still unsupported.
