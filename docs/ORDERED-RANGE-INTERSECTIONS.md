# Repeated integer range bounds

Multiple bounds and suffix comparisons now share the ordered
B-tree path. A covering integer walk can read cached keys and check
all restrictions without fetching heap rows. A row comparison
projecting a different column uses the heap. Negative integer
bounds use PostgreSQL's typed constant rendering.

With sequential scans disabled to exercise index selection on the
small fixture, both WAL layouts matched 54 PostgreSQL 18.7
observations. Planner cost estimates for small tables still differ.
This path preserves redundant conditions in EXPLAIN.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/ordered_intersections.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
