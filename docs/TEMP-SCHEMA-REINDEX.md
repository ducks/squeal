# Temporary schema reindexing

Slice 867 resolves a concrete temporary schema name only within its owning session. A rebuild stages the indexed tables together, retaining each logical identifier and advancing its storage generation. REINDEX SCHEMA CONCURRENTLY uses ordinary temporary rebuild semantics. Explicit transaction blocks remain disallowed.

All 13 observations matched PostgreSQL 18.7, with an additional transactional error assertion. The 51 combined temporary table, namespace and snapshot comparisons also passed. Before slice 869 the upstream temporary section differed only on the final mixed DROP TABLE. Reindexing another session's private catalog is unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_schema_reindex.py
python3 tests/temp_reindex.py
python3 tests/temp_namespace.py
python3 tests/temp_snapshot.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
