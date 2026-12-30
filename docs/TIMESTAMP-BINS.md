# Timestamp binning, truncation and construction

`date_bin` computes a fixed-width timestamp boundary relative to an
origin. The Euclidean remainder selects the earlier boundary when the
source precedes the origin and preserves exact multiples. Stride
conversion, origin subtraction and the resulting timestamp each have
range checks. An infinite source propagates. Infinite origins, infinite
strides, calendar months and nonpositive widths produce explicit errors.

`date_trunc` now covers microseconds through millennia. Weeks start on
Monday, including across years. For zoned timestamps, truncation below
one day retains the input offset during repeated local hours. Longer
periods resolve the new local midnight in the session zone.

`make_timestamp` combines checked Julian days and rounded wall-clock
microseconds. It accepts BC years and a clock of 24:00:00. The combined
value must fit the finite timestamp range.

The interval reader supports short units, adjacent units such as 1mon,
multiple fields and fractional milliseconds and microseconds. Exactly
half a microsecond rounds toward zero for interval fields. Integer
multiplication scales months, days and elapsed time separately.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_bins.py && python3 tests/date_constructors.py && python3 tests/epoch_interval.py && python3 tests/discovery_clock.py'
```

All 70 timestamp observations matched PostgreSQL 18.7. These include
the 23 unchanged date_bin, date_trunc and make_timestamp statements in
timestamp.sql, including the five multi-row VALUES comparisons. The
additional 98 calendar observations, 30 epoch and division comparisons
and 39 clock observations passed.

This slice covers binning timestamps without time zone. See
[zoned truncation and binning](ZONED-TRUNC.md) for explicit time zones
and the timestamptz overload. Interval
scaling covers finite intervals and smallint or integer factors. This
evidence is separate from a complete timestamp.sql regression result.
