# Naming an adopted index

An explicitly named primary or unique constraint takes ownership of
the existing index under its new name. Catalog publication preserves
the relation identity and reports the change as a notice. Replica
identity renames and partition dependencies remain unsupported.

Both WAL layouts matched 20 PostgreSQL 18.7 observations including
notices, rollback, duplicate rejection and identity checks.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/adopt_index.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 516 server tests passed and six were ignored.
