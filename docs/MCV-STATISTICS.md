# Two-column integer statistics

Slice 996 implements public-schema MCV statistics over two integer columns.
ANALYZE retains the 100 most frequent pairs from a full scan. Metadata
survives recovery and follows column and table drops. The differential
test matched PostgreSQL on 17 observations and lint passed. The new
recovery test passed. On base 67e031ae the wider suite reported two
failures in widening_join_keys_allow_safe_residuals_but_not_narrowing
and pagination_preserves_schema_errors_and_resource_limits.

Planner estimates, pg_statistic_ext_data, other statistics kinds,
sampling and expressions remain outside this slice.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/mcv_statistics.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
