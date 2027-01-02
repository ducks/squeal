# View rewrite and conflict aliases

Carry the alias for predicate binding through view rewrites. An INSERT
plan shows the underlying table name for a rewritten view even if the
view was aliased. Direct table plans retain explicit aliases. This
covers the simple views already supported by the insertion path.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/view_insert.py && python3 tests/view_check_option.py && python3 tests/conflict_explain.py && python3 tests/unique_pattern.py && python3 tests/partial_arbiter.py && make lint
```

PostgreSQL 18.7 matched 19 view insert and 17 check option observations,
105 expression index checks and 17 partial arbiter checks per WAL layout.
All 31 conflict plan checks and lint passed.
