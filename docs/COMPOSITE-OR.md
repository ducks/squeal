# Disjunctions under a composite key

An equality fixing the leading integer key lets a second key use
multiple equality probes. The planner keeps input order in EXPLAIN.
Execution sorts and deduplicates arguments, narrows the stored
position range by binary search and visits every matching row.

Both WAL layouts matched 17 PostgreSQL 18.7 observations including
multiple matches, duplicate and commuted alternatives, empty
results, nulls and restart. This path handles int4 literals and
default key order. Mixed operators and casts use other plans.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/composite_or.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
