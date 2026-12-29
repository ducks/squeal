# Timestamp series

Slice 409 supports generate_series(timestamp, timestamp, interval) as a single
projection or FROM source. The sign uses 30 days per month for interval
comparison. Each step applies calendar months with day clipping, then days,
then elapsed microseconds in a zone-independent calendar. Successor overflow
raises an error even at the endpoint.

A streaming scan can stop when enough rows pass the filter and OFFSET.
Sorting and aggregation still consume their input. The 10,000 candidate row
budget and statement timeout bound work even for infinite endpoints.
Timestamp with time zone, an explicit time zone argument and general
combinations of set-returning projections remain outside this slice.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_series.py && python3 tests/numeric_series.py && python3 tests/integer_series.py && python3 tests/uuid_functions.py'
```

All 29 timestamp observations matched PostgreSQL 18.7, including the five
unchanged timestamp.sql series statements. Coverage includes month clipping,
leap years, BC dates, descending and mixed steps, NULL, zero and infinite
steps, prepared types, correlated scans and overflow. Squeal also returned
2000-01-04 for a filtered infinite FROM scan with LIMIT and OFFSET and
reported SQLSTATE 54000 in four candidate budget checks. These native
resource checks are separate from reference comparisons.

The existing 30 numeric and 15 integer observations passed, as did 85 UUID
observations in each of the append and preallocated WAL modes. These
focused checks do not establish a whole timestamp.sql pass.

## Scan dispatch recheck

Slice 413 guards the streaming path with the first argument type. Both
`cargo build --bin squeal && python3 tests/timestamp_series.py` (29 observations)
and `target/debug/squeal-regress run --engine squeal --server target/debug/squeal --in-memory --reference-build .cache/core-reference --profile timestamp`
passed. `make lint` passed under Rust 1.86. Under Rust 1.99 the 202 diagnostics
matched the pre-existing counts by file and message, with no additional warnings.
