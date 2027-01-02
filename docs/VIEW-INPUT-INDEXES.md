# Temporary view input identities

The temporary catalog borrows an indexed table from the current
public snapshot. It must also register the index identities for
validation and release them with the table. Name collisions still
fail explicitly. This does not extend temporary view permissions.

All 23 view comparisons matched PostgreSQL 18.7. A fresh pg_regress
run in pair-GEIdpA matched test_setup, int8, select and plancache.
The earlier run in pair-P6a7rC failed plancache when replacing a view
that reads the indexed tenk1 table. Both runs failed create_index.

Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/temp_view_inputs.py && bash /tmp/focus951.sh target/debug/squeal && make lint
```

The focused command used the following local script.

```sh
$(cat /tmp/focus951.sh)
```
