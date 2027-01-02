# Temporary table locks

LOCK TABLE resolves a temporary relation through the session catalog
and records its OID and mode with the other transaction locks. A join
of pg_locks and pg_class now sees temporary identities. Rolling back to
a savepoint releases locks acquired after it. An explicit lock counts
as temporary access when rejecting PREPARE TRANSACTION.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_locks.py
python3 tests/relation_locks.py
make lint
```

The temporary lock suite matched 28 observations per WAL layout and
the relation lock suite matched 88 observations against PostgreSQL 18.7.
This does not change Squeal's serialized transaction model.
Lint passed.
