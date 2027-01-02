# Mixed table drops

Slice 869 partitions non-cascading DROP TABLE targets by namespace. Temporary and persistent targets execute in a single implicit or explicit transaction. The two groups each preserve their internal dependency checks.

All 16 observations matched PostgreSQL 18.7, including recovery after a missing persistent target, transaction rollback, qualified names and removal of both catalogs' entries. All 15 temporary cascade comparisons passed independently. Mixed IF EXISTS, CASCADE and prepared protocol targets remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/mixed_drop.py
python3 tests/temp_cascade.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
