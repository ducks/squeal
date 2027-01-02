# Counting restricted integer joins

A constant equality on an integer join key permits two restricted
index accesses. A disjunction referencing both inputs is checked on
their materialized pairs. A right-side disjunction can instead be
checked on the right bitmap and counted against the matching left
index range.

Both WAL layouts matched 24 PostgreSQL 18.7 observations including
comma joins, explicit inner joins, plans, counts and restart.
Unindexed joins and outer joins keep the previous execution path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bitmap_count_join.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
