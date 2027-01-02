# Nested bitmap predicates

Composite index conditions and simple comparisons can contribute
leaf bitmaps to a tree of unions and intersections. Grouping probes
retains enough expression structure for rechecks. Each leaf currently
walks the index, and candidates are checked again in heap order.

Both WAL layouts matched 23 PostgreSQL 18.7 observations including
nested disjunctions and restart. Tree depth is bounded, with the
ordinary plan used if work memory cannot hold the bitmaps.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bitmap_array.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
