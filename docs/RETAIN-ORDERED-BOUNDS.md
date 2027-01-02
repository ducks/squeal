# Ordered scans retain range bounds

A covering scan now uses the tightest leading integer bounds across the
intersection. Single keys reuse the bounded directory walk. Composite keys
seek by the leading column and still recheck suffixes against the index.

The bounded scan unit test again stops after the first requested match.
Live PostgreSQL matched 58 observations per WAL layout across restarts,
including descending composite scans and overlapping inequalities. This
does not add multi-column interval seeks.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/ordered_intersections.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 516 server tests passed and six were ignored.
