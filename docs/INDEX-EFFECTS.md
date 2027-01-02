# Index rebuilds with nested DDL

Slice 1005 applies the supported PERFORM wrapper once per indexed row
against a staged catalog. Recovery verifies the returned integer keys
without replaying writes. A concurrent table rebuild protects every
index on that table. A single-index rebuild permits a sibling index
to be dropped. This path requires a public-schema DROP INDEX target
and owner maintenance. General procedural DDL, writes through these
indexes and session-dependent function name qualification in
PL/pgSQL diagnostics remain limited.

14 differential observations through restart and 22 existing index
maintenance observations agreed with PostgreSQL. Replaying unchanged
create_index.sql lines 1142–1161 matched create_index.out 2870–2896.
Lint passed. The unit suite on 5d9bf6ac passed 516 checks with one
failure in snapshot_budget_counts_only_referenced_tables_and_checks_before_retention
at prepared_statement_tests.rs line 168.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/index_effects.py
python3 tests/routine_indexes.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
