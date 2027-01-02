# Limiting a single-valued DISTINCT

For an unordered projection of constants and integer columns, the executor
can stop after the first match if every projected column is constrained
to an integer literal by a top-level equality conjunct. It applies all
filters before stopping. Infallible integer restrictions precede the
equalities in that plan. EXPLAIN renders a Limit over the scan.

The optimization excludes windows, aggregation and DISTINCT ON. Columns
fixed only inside a disjunction still use ordinary duplicate elimination.
Parallel partial limits and broader equivalence proofs remain open.

Run from the repository root in nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/distinct_limit.py
make lint
```

Lint passed. All 16 plan and result checks matched PostgreSQL 18.7. No upstream file
credit is claimed from this focused comparison.
