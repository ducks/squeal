# Backward unique integer scans

The existing unique key directory now supplies ordered integer
queries using a single default-order unique key. Equal null entries
follow row position forward or backward with the scan, so a LIMIT
can stop inside a group. Expression and explicitly ordered indexes
remain outside this path.

Both WAL layouts matched 63 PostgreSQL 18.7 observations including
backward EXPLAIN output, duplicate nulls, ranges and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unique_order.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The isolated unit run passed 514 tests with six ignored.
Two unrelated partial integer staging budget assertions failed and
are addressed in slice 896.
