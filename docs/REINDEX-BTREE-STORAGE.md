# Rebuild primary and unique index storage

REINDEX INDEX validates primary and unique keys against current heap rows
before publishing the new filenode. The relation OID, heap persistence and
constraints remain unchanged. A duplicate aborts a unique rebuild before
the replacement becomes visible.

Both WAL layouts matched 37 observations against PostgreSQL with temporary
and unlogged tables, primary and unique indexes, and duplicate rejection.
The comparison checks identity continuity and file replacement inside each
server. The test avoids joining temporary tracking tables to pg_class,
which remains unsupported in this path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/reindex_btree_storage.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
