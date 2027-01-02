# Create temporary tables from query results

Temporary targets accept SELECTs over either the current transaction snapshot or the session catalog. Mixed sources are rejected. Only OID reservations reach shared storage. All 17 comparisons matched PostgreSQL, including savepoint rollback, peer isolation and error recovery.

Run `cargo build --bin squeal && python3 tests/temp_ctas.py` and
`make lint test` inside nix-shell.

## Temporary CREATE TABLE AS commit actions

A temporary target now records its commit action by relation identity.
The query populates the table before the transaction ends. DELETE ROWS
clears it and DROP removes it. Skipping an existing table preserves
its original action.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/drop_temp_commit.py
make lint
bash scripts/index-prerequisites.sh target/debug/squeal test_setup temp
```

Lint passed. PostgreSQL 18.7 matched all 84 observations on each WAL
layout. The replay passed test_setup. The two CTAS actions matched
in temp, which still failed on an index expression, dynamic SQL,
foreign keys and partitioned temporary tables.
