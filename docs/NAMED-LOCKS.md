# Explicit relation locks in named schemas

Slice 259 integrates named relation lookup with lock permissions and DROP
VIEW CASCADE. A view and table in separate schemas may share a spelling.
Their OIDs and grants stay independent. Diagnostics use the original SQL
identifier even when the catalog key includes a namespace OID.

This integration keeps the serialized transaction model documented in
[Relation locks](RELATION-LOCKS.md). A transaction already holds the database
guard at explicit lock acquisition.

## Verification

Use the pinned PostgreSQL 18.7 shell.

```sh
cargo build --bin squeal
python3 tests/recursive_view_locks.py
python3 tests/named_relations.py
make lint test
```

The upstream comparison runs test_setup and lock in sequence against a fresh
regression database, with the pinned copy directory and regression module.
Both unchanged scripts passed. The recursive lock tests also matched PostgreSQL in 70 observations including named lookup and permission messages.
