# Window scans over point distances

Slice 1152 lets the table scan supply rows for row_number over ascending
point distances. Sequential scans are bounded by the single-heap
row cap and work_mem does not select external sorting. The window
evaluator retains ordering and assigns numbers before final paging.
All 17 new PostgreSQL observations and 24 existing rank observations
matched. Tests include CTAS over 10,003 rows with duplicates, NULL
and a spatial predicate.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/point_window.py
python3 tests/spatial_rank.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
