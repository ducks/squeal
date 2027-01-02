# Bitmap intersections with array probes

Same-key comparisons joined by OR can supply an integer array
probe in a bitmap intersection. Equality probes deduplicate values.
Inequalities take the extreme bound. Heap rechecks retain the
original expression, including argument order and commutation.

Both WAL layouts matched 15 PostgreSQL 18.7 array probe observations
and 74 existing bitmap observations. Mixed operators and casts retain
the prior planner paths.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bitmap_array.py
python3 tests/bitmap_ops.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
