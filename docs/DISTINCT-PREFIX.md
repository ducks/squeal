# Incremental DISTINCT from an index prefix

With sequential scans and hash aggregation disabled, simple integer
DISTINCT projections can scan a shorter ordinary B-tree in key order.
The executor visits heap rows by index position and sorts remaining
keys within each run before deduplication. Expression and partial
indexes remain excluded. This does not attempt general cost comparison
between alternative access paths.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/distinct_plan.py && python3 tests/select_distinct_on.py && make lint
```

20 ordinary DISTINCT comparisons matched PostgreSQL, as did 76 DISTINCT ON
checks for each WAL layout.
Lint passed.
