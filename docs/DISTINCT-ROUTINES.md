# Routine safety in DISTINCT

A single integer PL/pgSQL call on a literal argument may still be
volatile. Each input row causes one evaluation. For parallel-safe
functions eligible under scan cost settings, workers sort and remove
local duplicates. The coordinator combines the ordered results with
a sorted set. Other routines remain serial and can use a covering index
to determine the number of evaluations. Binding consults the catalog
by routine identity, including after replacement.

The comparison uses a vacuumed table. PostgreSQL chose a sequential
scan on the same data after ANALYZE alone, where Squeal selected the
index-only plan. Visibility-map costs, general function expressions
and other return types remain gaps.

Run from the repository root inside nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/distinct_routines.py && python3 tests/parallel_distinct.py && make lint
```

16 routine observations and 20 parallel DISTINCT observations matched
PostgreSQL with VACUUM ANALYZE.
Lint passed.
