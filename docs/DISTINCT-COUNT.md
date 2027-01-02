# Counts over DISTINCT subqueries

For a simple count over a table subquery with integer projections,
each hash entry stores only unique grouping columns, with
NULL treated as a group value. The verbose plan retains repeated
columns in the projected row. The count handles empty input directly.

This path supports up to eight integer grouping columns within the
existing 10,000-row grouping budget. Verbose plan rendering assumes
an unaliased public table. Other query shapes retain existing execution.

Reproduce at the repository root inside nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/distinct_count.py && python3 tests/distinct_plan.py && make lint
```

All 12 count comparisons and 39 related DISTINCT observations
matched PostgreSQL. Lint passed.
