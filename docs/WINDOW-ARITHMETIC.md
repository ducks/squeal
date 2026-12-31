# Arithmetic over row numbers

Squeal can use `row_number() OVER ()` in arithmetic and cast expressions
in SELECT targets. The existing execution context supplies a one-based
bigint index after filtering and before final ordering and pagination.
The binder rejects window functions used inside aggregates or WHERE.

A nonrecursive WITH query can pass ordered rows through up to six
single-consumer SELECTs. Each step reads its immediate predecessor by
name. The parser preserves aliases and creates nested derived scans,
so a volatile expression materialized in the first step can be read
more than once without drawing another value. A later step can aggregate
the resulting row numbers as ordinary columns.

## Verification

Run from the repository root in the Nix shell with the pinned PostgreSQL
18.7 reference installed.

```sh
cargo build --bin squeal
python3 tests/window_arithmetic.py
python3 tests/row_number.py
python3 tests/derived_tables.py
python3 tests/values_cte.py
python3 tests/ordered_lag.py
make lint
```

The new test compared 22 observations with PostgreSQL, including result
types, errors, empty input, aliases, a volatile source, and two thresholds
on 1,000 sorted values. It exercises arithmetic inside the empirical
distribution checks in random.sql using independent SQL probes.
The existing suites matched 26 row-number, 53 derived-table, four VALUES
and 22 ordered-lag observations. Lint passed.

## Limits

A chain must use one direct input at each step and cannot contain a set
operation or a separate membership subquery. Repeated or branching CTE
references still require a shared materialization plan. Row-number
arithmetic excludes ordered windows, set expansion and GROUP BY in the
same SELECT. More general window frames and partitioning remain open.
These focused comparisons do not count as a complete upstream file.
