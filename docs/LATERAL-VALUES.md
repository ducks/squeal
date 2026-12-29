# Lateral VALUES

Slice 369 supports `LATERAL (VALUES ...)` in a comma-separated FROM list.
The binder resolves each expression against preceding sources, including
earlier lateral rows. It chooses a common type for each output column and
applies the same column alias rules as ordinary derived tables. The executor
evaluates each row against the current input tuple and retains the existing
cross join budgets.

## Limits

This path accepts at most 512 VALUES rows, 512 total source columns,
10,000 expanded candidate rows and 32 MiB of charged row data. It rejects
volatile expressions, scalar subqueries inside the rows and direct view
sources alongside lateral VALUES. General lateral SELECT execution and
explicit JOIN LATERAL syntax remain outside this slice.

## Evidence

The following command uses the PostgreSQL 18.7 installation and unmodified
source under `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/lateral_values.py && python3 tests/width_bucket.py && python3 tests/tid_ranges.py && python3 tests/values_joins.py && python3 tests/numeric_series.py'
```

Squeal matched 20 PostgreSQL observations, including the exact 12-row
width_bucket statement extracted from numeric.sql. Cases include qualified
and unqualified references, multiple inputs, chained lateral sources,
partial aliases, NULL, empty input, prepared parameters, text and binary
results and errors. Successful responses compare protocol frames and
error cases compare SQLSTATE. Five Squeal-only checks cover unsupported
expressions and row, input and memory limits.

Adjacent suites matched 24 width_bucket checks, 34 TID range observations,
11 VALUES join checks and 30 numeric series observations. These focused
results do not qualify the entire numeric.sql file.
