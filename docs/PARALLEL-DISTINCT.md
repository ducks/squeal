# Parallel integer DISTINCT

Workers hash individual integer columns and keep one representative
per key. They sort their local groups with nulls last. The coordinator
merges the sorted streams and removes duplicate keys across workers.
EXPLAIN shares the worker count and eligibility checks with execution.

The existing ceiling of 10,000 input rows for parallel grouping applies.
Larger inputs keep the serial path. A first probe with 10,004 rows confirmed
the planner refused that parallel plan. The differential case uses exactly
10,000 rows including nulls and negative values. Parallel functions, index
paths, limits, filters and compound keys are outside this slice.

Reproduce in nix-shell at the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal
python3 tests/parallel_distinct.py && python3 tests/distinct_plan.py && make lint
```

Both sets of 14 observations matched PostgreSQL.
Lint passed.
