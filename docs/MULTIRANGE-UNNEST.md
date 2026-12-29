# Multirange expansion and operations

A single unnest call can supply the sole target of a SELECT without FROM
or WHERE. In FROM it uses the existing table-function executor, including
correlated arguments, aliases and row limits. The binder resolves the
component range type from the input multirange. The executor emits the
normalized components in order and produces no rows for a null or empty
input. Array unnest shares the same path.

The numeric, timestamp, timestamptz, date and bigint multirange constructors
use the range aggregation codecs. Explicit VARIADIC accepts one array of
the matching built-in ranges. Bound accessors inspect the two outside
edges. For typed multiranges, overlap, containment and subtraction walk
sorted components. Subtraction reverses inclusion at each cut and keeps
a right component available when it crosses multiple left components.
Positional tests use the outside edges even when the inputs have gaps.
Union and intersection reuse the normalization and intersection code.

## Differential checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_unnest.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/lateral_input_info.py && python3 tests/text_multirange.py && python3 tests/int4multirange.py && python3 tests/range_aggregates.py && python3 tests/range_operators.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
```

The new test matched 344 observations against PostgreSQL 18.7, including
the three unnest SELECTs and 241 standalone operator SELECTs at lines
168–432 of the pinned multirangetypes.sql. It compares successful wire
frames for built-ins, verifies user-defined result OIDs against each
server's own catalog and compares user-defined labels and rows. Negative
checks compare SQLSTATE. Extra comparisons exercise typed empty arrays,
null members, text parameters with binary results, lateral scans, named
predicates and 25 pairs of inputs with open, closed or unbounded endpoints.

The existing tests matched 33 array and diagnostic checks plus Squeal
limits, 93 text multirange observations per storage layout, 139 integer
multirange checks, 232 aggregate checks and 423 range operator checks.
Strict lint passed.

## Remaining gaps

Multirange table storage, indexes, planner statistics, arbitrary combinations
of set-returning projections and multiple unnest arguments remain outside
the slice. The new typed set operations and named predicates apply to the
component-vector representation. Integer int4multirange retains its
existing compact representation and predicate subset. The differential
tests do not qualify a complete upstream file.
