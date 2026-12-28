# Create temporary tables from query results

Temporary targets accept SELECTs over either the current transaction snapshot or the session catalog. Mixed sources are rejected. Only OID reservations reach shared storage. All 17 comparisons matched PostgreSQL, including savepoint rollback, peer isolation and error recovery.

Run `cargo build --bin squeal && python3 tests/temp_ctas.py` and
`make lint test` inside nix-shell.
