# Pretty expression index definitions

Full pg_get_indexdef output now uses the same pretty expressions as
column descriptions while preserving per-key options and the index
suffix. This covers concatenations and other keys with an existing
pretty form. Unsupported predicate formatting still fails explicitly.

Both WAL layouts matched 54 PostgreSQL 18.7 observations for
operator and function concatenation, including restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/concat_unique.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The initial unit run failed two unrelated integer directory budget assertions. With slice 896 on 42b1ced1, both passed.

Lint passed. 516 server tests passed and six were ignored.
