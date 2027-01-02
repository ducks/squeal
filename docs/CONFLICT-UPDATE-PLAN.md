# Conflict update plans

EXPLAIN (COSTS OFF) binds INSERT VALUES conflict update assignments
and predicates using the same mutation binder as execution. It shows
the inferred arbiter indexes and renders simple integer and text
comparisons with the correct target or excluded qualifier. A missing
excluded column fails during planning. The table remains unchanged.
Aliased targets, subplans, whole rows and JSON format remain unsupported
by this path.

Run from the repository root inside nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/conflict_explain.py && python3 tests/conflict_alias.py && python3 tests/unique_pattern.py && make lint
```

20 initial plan comparisons passed. Repeating python3 tests/conflict_explain.py
with the additional invalid assignment passed all 21. The 28 alias checks
and 90 pattern checks on each WAL layout matched PostgreSQL.
Lint passed.
