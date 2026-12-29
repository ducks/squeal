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
Separate Squeal checks rejected excessive row counts and oversized results
with 54000 and floating-point variance with 0A000.

The unchanged numeric regression uses exponents 131071 and -16383 that
remain outside Squeal's decimal bounds. The probes use smaller exponents
within those bounds. Parallel aggregate execution and floating-point
statistics remain outside this slice. These checks confer no upstream file
pass or durability credit.
