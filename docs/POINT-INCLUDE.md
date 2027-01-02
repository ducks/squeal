# Included columns in point SP-GiST

Slice 1153 captures floating-point payloads with partitioned point keys.
Covered projections reconstruct the key and included values by
their original row position. Eleven point-specific checks and 26
existing spatial payload checks matched PostgreSQL. These covered
NULL keys, updates, EXPLAIN and reopening existing spatial data.
Included fields remain limited to integers, double precision and
boxes.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/point_include.py
python3 tests/spatial_payloads.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
