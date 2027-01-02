# Concurrent unique index replacement

PostgreSQL 18.7 matched all 41 observations per WAL mode. After duplicate
failures the original invalid index and two independent invalid
replacements remain visible after restart. Dropping the replacements
does not remove the original. This covers failed standalone unique
index builds. Other failure classes still discard staged changes.

Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/invalid_unique.py && make lint
```
