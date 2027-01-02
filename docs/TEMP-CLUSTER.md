# Session-local clustering

Slice 1009 routes CLUSTER USING and ALTER TABLE CLUSTER ON through the
session-local catalog. Rewrites keep the clustering preference and
invalidate cached metadata. Other temporary rewrites and unsupported
index methods retain their existing restrictions.

11 checks agreed with PostgreSQL, including transaction rollback,
physical scan order, duplicate-free UUID values and a null key.
Lint passed. Large single-table scans remain separate.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_cluster.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
