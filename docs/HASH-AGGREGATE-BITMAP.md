# Hash count bitmaps

A repeated hash candidate can use the existing bitmap executor for
count(*). The executor visits the heap in slot order and rechecks
equality for matching hash codes. A single hit and disabled bitmap
scans retain the ordinary direct path. This is a local heuristic for
counts and does not model PostgreSQL's full cost estimates.

PostgreSQL 18.7 matched 82 hash observations per WAL layout including
restart, repeated keys, collision rechecks and plans.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/hash_indexes.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. At base 99d568a3 plus this change, 515 unit tests
passed, six were ignored and one stale rejection of a supported
descending unique key failed. Slice 875 updates that assertion.
