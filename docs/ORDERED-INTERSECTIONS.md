# Ordered index intersections

An integer equality against a constant array can participate in an
ordered B-tree plan alongside IN and other equality conditions.
Repeated IS NULL conditions are retained and rechecked. The same
evaluator preserves SQL null behavior for null and all-null arrays.

Both WAL layouts matched 24 PostgreSQL 18.7 observations including
cross-width arrays, contradictions, repeated null tests and restart.
This path requires constant integer arrays and equality ANY.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/ordered_intersections.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
