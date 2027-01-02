# Parallel DISTINCT over covering indexes

With parallel setup and tuple costs and size thresholds set to zero,
the planner can use contiguous B-tree ranges for limited DISTINCT queries.
The leader and workers retain the first position in each equal-key run.
Their ranges already follow global index order. The final Unique step
handles duplicates at range boundaries before applying the limit.

The worker estimate uses packed integer key and tuple pointer sizes.
It approximates leaf occupancy. It does not model every B-tree page
layout. The path requires all key columns, integer values, no final
resort, and at most 10,000 input rows. The differential checks include
one and two workers, dense repeats and an unordered limit larger than the
number of groups. For that last query the test compares all rows without
requiring an unspecified ordering.

Run in nix-shell at the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/distinct_plan.py && python3 tests/select_distinct_on.py && make lint
```

39 ordinary DISTINCT comparisons and 76 DISTINCT ON comparisons on each
WAL layout matched PostgreSQL.
Lint passed.
