# Integer SUM

Slice 011b130 binds integer SUM calls in SELECT lists and ORDER BY.
The argument can be a supported integer expression, including a column
from a join. SUM over smallint or integer returns bigint. SUM over
bigint returns an exact numeric value. The executor uses signed 128-bit
accumulators within the existing input row bound. Up to 128 aggregate
slots are available. Identical nonvolatile arguments share a slot.

The scan evaluates WHERE before accumulating each row. NULL values
do not contribute. An ungrouped aggregate returns one row with NULL
for each sum without contributing inputs, including an empty source.
The normal result pipeline applies sorting, DISTINCT, OFFSET and LIMIT
to aggregate results. Nonaggregated column references require grouping.

The supported syntax places the call directly in a projection or ordering
expression. Expressions wrapping SUM, nested calls, noninteger inputs,
aggregate FILTER and DISTINCT arguments, windows and aggregate views
remain outside this slice. Ordinary views may supply rows to a SUM.

## Verification

Run in the Nix shell with Rust 1.86 and the PostgreSQL 18.7 reference.

```sh
cargo build --bin squeal && python3 tests/sum.py
make lint test
```

All 29 observations matched the reference, including column metadata,
empty and all-NULL inputs, repeated expressions, joined rows, totals
outside the input type's range, invalid aggregate contexts and four
extended protocol conversations with binary output. Separate native
checks originally rejected numeric and float8 inputs and storage in a view.
[Numeric aggregates](NUMERIC-AGGREGATES.md) now cover decimal inputs.
Lint passed. The unit suites passed 415 Rust tests with six ignored
and 24 Python tests.
