# Relation locks for statistics maintenance

PostgreSQL 18.7 takes ShareUpdateExclusiveLock on the table before the
index when updating index statistics. Table statistics need only the table
lock. The transaction records each relation and mode once, alongside locks
requested through LOCK TABLE. This set feeds pg_locks and is restored at
savepoints. Commit and rollback discard the set. The database guard still
serializes transactions, so this does not model PostgreSQL lock concurrency.

The focused Rust test creates a table and index, resolves their OIDs and
registers the locks through the transaction interface. It queries pg_locks
by relation, backend PID and grant status after repeated requests, rollback
to a savepoint, commit and full rollback. The SQL functions that supply
these OIDs are integrated separately. This slice alone adds no upstream
file pass.

```sh
TMPDIR=/tmp nix-shell --run 'make lint && cargo test --bin squeal relation_stats_locks && cargo build --bin squeal && python3 tests/relation_locks.py'
```

The focused transaction test passed. All 88 explicit lock observations
matched PostgreSQL 18.7 across the initial run and restart.
Lint passed.
