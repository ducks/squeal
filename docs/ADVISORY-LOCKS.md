# Advisory locks

The server tracks shared and exclusive advisory locks in the current database.
The single 64-bit and paired 32-bit key spaces are distinct. Session acquisitions
are counted and survive rollback. Transaction acquisitions follow savepoints
and expire with the transaction. Disconnected owners are discarded before
checking or listing locks.

Support is limited to scalar calls without a FROM clause and advisory rows in
pg_locks. Try calls report conflicts immediately. A conflicting blocking call
returns SQLSTATE 55P03 because waiting under the catalog mutex would prevent
another session from unlocking. The hub is local to the running server.

Run `cargo build && python3 tests/advisory_locks.py` in nix-shell for 22
observations against PostgreSQL 18.7 across two connections. The unchanged
advisory_lock script also matched in an isolated pg_regress run.
