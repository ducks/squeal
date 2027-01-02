# Concurrent single-index drops

The maintenance worker stages a single index removal outside the
publication lock. A generation mismatch requires a retry on the latest
catalog with the original identity checked first. Session-local
indexes use the temporary catalog. The existing conditional-drop
handler reports an absent target. Concurrent drops reject explicit
transactions, CASCADE and multiple targets. This does not implement
PostgreSQL's multi-phase lock protocol.

Both WAL layouts matched 33 PostgreSQL 18.7 observations including
rollback, conditional notices, temporary indexes and restart.
Lint passed and 516 unit tests passed with six ignored.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/drop_indexes.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
