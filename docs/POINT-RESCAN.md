# Correlated point-distance ordering

Slice 1154 evaluates two distance targets for each outer row over a
partitioned point index. The second comparison orders ties even
when a NULL first target gives NULL distances throughout the scan.
The implementation visits all partition entries and sorts computed
pairs in memory. Eight PostgreSQL observations matched including a
10,003-row table, equal primary distances and NULL targets. This
path handles two ascending expressions over one indexed point.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/point_rescan.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
