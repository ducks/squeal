# Public base types in temporary tables

Temporary statements borrow completed base definitions and their I/O
routines from the public snapshot. Temporary attribute lookup uses that
same snapshot for physical layouts. A type with a live temporary column
cannot be dropped through the base type path. Cascading temporary column
removal remains unsupported.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/temp_base_types.py
python3 tests/temporary_like.py
python3 tests/base_typmods.py
make lint
```

PostgreSQL 18.7 and Squeal matched on 20 temporary base observations,
39 LIKE observations and 14 modifier observations per WAL layout.
Lint passed. The unchanged create_type replay now matches through
temporary table output. Hard errors from widget input validation and
array and row validation remain open.
