# SP-GiST kd_point_ops

Slice 1020 parses the point operator class, records its identity in index
definitions and pg_index.indclass, and starts the alternating point
split axis at Y. The class persists with the index and incompatible
column types fail explicitly. Ten PostgreSQL comparisons passed with
NULLs, duplicate point coordinates, catalog lookup, query results and
SQLSTATE for a mismatched key type. Point-specific covering scan plans
are handled separately.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/kd_points.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
