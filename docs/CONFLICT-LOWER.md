# Unique lower() conflict targets

Conflict keys now distinguish a plain column from lower(column). Each
inferred index must match the transformation as well as any explicit
operator class and collation. The write path compares lower keys with
the same ASCII case folding used by the unique index. Plain text keys
retain exact comparison. Multiple NULL entries remain distinct unless
the inferred index requests NULLS NOT DISTINCT.

This slice covers text and varchar with lower(). Partial indexes,
general expression targets and locale-sensitive case folding remain
outside its scope.

Reproduce in nix-shell at the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/unique_pattern.py && python3 tests/conflict_batch.py && make lint
```

90 observations matched PostgreSQL per WAL layout through restart,
including updates, repeated terms and NULLs. All 35 batch checks passed.
Lint passed.
