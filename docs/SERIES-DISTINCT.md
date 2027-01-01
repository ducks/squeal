# Unordered DISTINCT on series

A single bounded integer series can sort the complete projection when
hash aggregation is disabled and no order was requested. The executor
sorts projected values before removing adjacent duplicates. EXPLAIN
uses the same key formatting as an explicit sort. Partially covered
ordering and joins retain the previous fallback. This is an in-memory
sort with the existing result size limits. It does not implement disk
spilling, parallel workers or DISTINCT planning over arbitrary tables.

Run from the repository root in nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/explain_series.py
python3 tests/integer_series.py
make lint
```

Lint passed. All 34 series plan and result observations and 15 integer series
observations matched PostgreSQL. No additional file credit is claimed.
