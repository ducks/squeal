# Aliased conflict plans

EXPLAIN (COSTS OFF) displays the INSERT alias and uses it when referencing a
target field. Whole-row null checks are rendered only after verifying that
the bound fields cover the target or proposed row in order. The existing
binder validates casts without executing assignments. Nested subplans,
JSON format and other record comparisons remain outside this slice.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_explain.py && python3 tests/conflict_alias.py && python3 tests/row_assignment.py && make lint
```

PostgreSQL 18.7 matched on 26 plan, 28 alias and 24 assignment checks.
Lint passed.
