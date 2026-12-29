# Timestamp age and elapsed differences

Slice 410 adds single- and two-argument `age` for timestamps without time
zone. The single-argument form uses the transaction date at midnight in
the session time zone. The calculation separates calendar months, days and
time of day. It borrows days from the earlier month when needed, so a leap
February can change the result.

Elapsed subtraction keeps its checked signed 64-bit microsecond difference.
Both operations propagate signed infinite differences and reject like
infinities with SQLSTATE 22008. Verbose interval output now includes year,
month and day fields. The sign of the leading component controls the
trailing `ago` marker, with relative signs on mixed components.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_age.py && python3 tests/epoch_interval.py && python3 tests/time_zones.py && python3 tests/timestamp_fields.py && cargo fmt --check'
```

All 128 age and subtraction statements matched PostgreSQL 18.7. The test
runs the sixteen timestamp subtraction and age statements from the pinned
script with independent input rows in postgres, postgres_verbose and
iso_8601 modes. It compares wire values, column names and types, and error
fields. Additional cases include month ends, a BC boundary, both signs of
overflow, mixed signs, NULL, infinities and transaction-local time zones.

The 30 epoch and division comparisons, 49 time zone conversion observations
and 100 timestamp field comparisons also passed, along with formatting.

The timestamptz age overload and general interval comparisons remain outside
the slice. These targeted checks do not qualify the whole upstream file.
