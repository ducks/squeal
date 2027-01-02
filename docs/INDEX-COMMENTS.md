# Index comments

COMMENT ON INDEX resolves a user index, checks ownership through its table
and records the relation-level description at attribute zero. An empty
string or NULL removes the description. Dropping an index releases its
comment before the name can be reused. Recovery accepts relation-level
index descriptions and rejects nonzero attribute numbers on them.
System index comments and index column comments remain unsupported.

Run from the repository root in nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_comments.py
make lint
```

Lint passed. Each WAL layout matched 26 observations including rollback, primary key
indexes and restart. No file credit is claimed from this comparison.
