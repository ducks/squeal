# Conflict error locations

Report the ON position and inference hint for an UPDATE without a target.
Identify qualified SET targets and explain that the target relation cannot
qualify a SET column. Distinguish inaccessible EXCLUDED fields in RETURNING
from unrelated missing tables. The parser still handles only a subset of
assignment syntax, and missing inference key hints remain separate.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_binding.py && python3 tests/conflict_alias.py && python3 tests/conflict_batch.py && python3 tests/insert_returning.py && make lint
```

PostgreSQL 18.7 matched on 26 binding checks per WAL layout, 28 alias, 35
batch conflict and 18 RETURNING observations. Lint passed.
