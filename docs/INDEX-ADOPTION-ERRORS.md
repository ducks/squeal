# Invalid index-backed constraints

Constraint adoption checks the target relation kind and the unique
index's null semantics. A non-default sort order points to the PRIMARY
or UNIQUE keyword of the ALTER TABLE command. These diagnostics do
not extend partitioned constraint support.

Both WAL layouts matched 42 PostgreSQL 18.7 observations including
error codes, messages, details and positions.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unique_order.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 516 server tests passed and six were ignored.
