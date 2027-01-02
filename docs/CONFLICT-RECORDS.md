# Whole-row conflict expressions

Scalar qualified stars bind to the range variable's fields in column order.
Comparing those records for equality or inequality treats matching null fields
as equal. A cast to text uses the existing record formatter.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/row_assignment.py && python3 tests/conflict_batch.py && make lint
```

All 19 assignment and 35 batch conflict checks matched PostgreSQL 18.7,
including repeated proposals, nullable records, missing aliases, RETURNING and
casts. Lint passed. Expansion inside ROW, logical ordering for reordered
partition leaves, ordered comparisons with nulls and EXPLAIN remain open.
