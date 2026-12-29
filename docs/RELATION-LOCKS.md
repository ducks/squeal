# Explicit transaction relation locks

Slice 254 tracks the eight SQL relation lock modes while the transaction
owns the database guard. Repeated acquisitions deduplicate by relation and
mode. Savepoints retain the earlier set, rollback restores it, and transaction
end releases it. Explicit locks surface through pg_locks alongside advisory
and predicate locks.

LOCK TABLE follows view dependencies under the owner and includes descendants
of inherited tables unless ONLY is specified. Named UPDATE grants on
bootstrap-owned public tables and views authorize locks. They survive restart
and are reflected in pg_class.relacl. General DML by switched roles remains
outside the supported surface.

The existing guard serializes transactions. BEGIN may wait for another
transaction. NOWAIT has no additional contention point after BEGIN. Concurrent
compatible locks, automatic locks acquired by DML, temporary tables and
multiple targets in one statement are outside this slice.

## Reproduction

Run in the pinned development shell.

```sh
cargo build --bin squeal
python3 tests/relation_locks.py
python3 tests/advisory_locks.py
make lint test
```

The paired test compares 88 observations against PostgreSQL 18.7 across
restart. The unchanged lock.sql probe also requires named search paths,
additional view definitions and the atomic test export.
