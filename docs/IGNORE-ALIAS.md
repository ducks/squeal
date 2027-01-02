# Conflict inference hints

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0, ran

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_binding.py && python3 tests/conflict_alias.py && python3 tests/conflict_batch.py && python3 tests/insert_returning.py && make lint
```

PostgreSQL 18.7 matched all 40 binding observations per WAL mode, 28 alias,
35 batch and 18 RETURNING observations. Lint passed. Missing columns
use the visible alias in DO NOTHING. Only updates expose EXCLUDED.
Distant misspellings still receive no suggestion. This checks binding
diagnostics, without measuring concurrent conflict resolution.
