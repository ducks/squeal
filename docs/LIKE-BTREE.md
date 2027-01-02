# Rebuild LIKE B-tree indexes against the target columns

LIKE rebinds catalog index definitions against the merged table
and assigns fresh names. Unique constraints remain constraints.
Duplicate errors on partial column indexes include the index and key.
Unsupported index methods and invalid unique indexes fail explicitly.

Both WAL layouts matched 12 live PostgreSQL observations including
partial uniqueness, expression index identity and recovery after
the source table is dropped.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_btree.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
