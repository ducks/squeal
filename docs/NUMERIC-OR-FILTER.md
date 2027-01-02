# Mixed integer disjunctions

Integers share one internal value representation. Cross-width
comparisons now retain the original operand types so EXPLAIN can
distinguish an explicit narrowing cast from a wide literal. The
planner can recheck casted disjunctions over the leading equality
bitmap. It keeps the cast filter outside the index condition.

Both WAL layouts matched 18 PostgreSQL 18.7 observations including
bitmap plans, numeric sequential filtering and restart. This change
covers comparisons and does not alter arithmetic operator promotion.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/numeric_or_filter.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
