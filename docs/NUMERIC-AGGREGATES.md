# Numeric aggregates

SUM and AVG align signed integer coefficients to the greatest input scale.
MIN and MAX compare the original numeric values, retaining their display
scale. The sample and population variants of variance and standard deviation
accept numeric and integer inputs. VARIANCE and STDDEV select the sample
variants. NULL inputs do not contribute.

Variance uses the exact difference between the row count times the sum of
squares and the square of the sum. This allows large common offsets to cancel
before the result is rounded. Standard deviation takes the square root at
the same scale as the rounded variance. The sample variants return NULL
for fewer than two inputs, even when the sole value is NaN or infinity.

An ungrouped query consisting of numeric aggregates over one direct series
streams up to 100,000 inputs. Grouped queries and materialized series keep
their existing 10,000-row limits. The group memory budget accounts for
coefficient growth and retained extrema.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_aggregates.py && python3 tests/sum.py && python3 tests/numeric_series.py && python3 tests/decimal_arithmetic.py'
```

PostgreSQL 18.7 and Squeal matched on 31 numeric aggregate observations,
70 SUM and related aggregate comparisons, 30 numeric series observations
and 316 decimal arithmetic checks. The aggregate probes include binary
results, FILTER, grouping, empty inputs, special values, scale ties,
100,000-row sums, cancellation around 9e3000 and rounding near 12.5e-1000.
After integration with large decimals, the following command matched 35
aggregate and 83 scalar function observations.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/numeric_aggregates.py && python3 tests/numeric_functions.py'
```

Additional probes cover cancellation around 9e131071, the variance
rounding boundary with a 1e-16383 adjustment, a 4097-digit sum, numeric
overflow, the maximum factorial output length and LCM overflow.
Each aggregate state limits cumulative coefficient conversion to 2,000,000
decimal digits. Separate Squeal checks exercise this budget and the series
row limit (54000). Parallel aggregation and floating-point statistics
remain unsupported. These checks confer no whole-file or durability credit.
