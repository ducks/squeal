# Bitmap probes grouped by operand type

An equality on a leading integer field narrows the search before
each group probes the second field. The planner separates null tests
and argument widths. Execution unions the exact positions, then
checks the original expression in heap order.

Both WAL layouts matched 26 PostgreSQL 18.7 comparisons including
mixed integer widths, null probes and restart. Casts on the indexed
column remain residual filters.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/numeric_or_filter.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
