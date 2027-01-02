# Column default expression diagnostics

Column defaults check arguments before classifying aggregate or set calls.
Row references, subqueries and forbidden calls now carry source positions
for the offending node, including grouped expressions. Subqueries parse
in a private scope and are rejected before binding a stored default.

PostgreSQL matched 20 SQLSTATE, message and position comparisons on each
WAL layout across restart. This covers CREATE TABLE column definitions.
ALTER COLUMN and function defaults keep their existing validation.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/default_clause_errors.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
