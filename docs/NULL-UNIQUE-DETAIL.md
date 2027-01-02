# Null duplicate key details

SQL nulls in duplicate keys render as the word null. Empty strings
still contribute zero characters. This applies to insertion and
index creation on existing rows. Other diagnostics and data wire
encoding are unchanged.

Both WAL layouts matched 38 PostgreSQL 18.7 observations including
mixed null and empty text, rollback and restart. Lint passed.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_dedup.py
make lint
```
