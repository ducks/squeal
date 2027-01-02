# Partitioned rebuild diagnostics

Slice 860 detects mismatched index and table targets and disallows transactional rebuilds of public partitioned tables and indexes. Explicit REINDEX CONCURRENTLY transaction checks still run through the existing maintenance path.

All 20 observations matched PostgreSQL 18.7. The comparison includes SQLSTATE, messages and transaction error context as well as the partition tree before and after rejection. Recursive rebuilds, temporary partitioned catalogs and scoped partition targets remain outside this change.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/reindex_check.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.

Lint passed. The initial unit run on the pre-896 base reported the
two integer group budget test failures addressed separately in
98bd78db. Rerun the suite with that correction included.
