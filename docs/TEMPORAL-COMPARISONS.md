# Temporal comparisons and date display

Slice 584 compares mixed date, timestamp and timestamptz values in a wider
microsecond range, with separate endpoints for infinity. Converting a local
value to UTC can cross the timestamp limit. Comparisons still order these
finite values, while explicit casts keep their range errors.

DateStyle tracks format and order separately. German, SQL, Postgres and ISO
display apply to dates and both kinds of timestamp. Filter plans render date
constants in the session format. BETWEEN supports negation and symmetric
bounds, with SQL null semantics.

## Local evidence against PostgreSQL 18.7

Run from the checkout with the pinned reference build installed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/temporal_comparisons.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/settings_wire.py && python3 tests/date_input_order.py && python3 tests/date_constructors.py'
TMPDIR=/tmp nix-shell --run 'make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal settings::tests'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && bash /tmp/sqhor.sh target/debug/squeal'
```

The differential checks matched 61 comparison and display observations,
161 date input observations and 98 constructor and truncation observations.
All 19 settings wire tests, seven settings unit tests and lint passed.

The last command used a local wrapper around the pinned pg_regress with
`--use-existing date time timetz timestamp timestamptz interval horology`
on a fresh in-memory Squeal server. Run `pair-CYQfE4` passed all six prerequisites.
The comparison section of horology.sql (lines 318–454) still differed for
the POSIX time zone UTC-2, covered by a parallel slice. The differential
test independently exercises the lower limit with Asia/Tokyo.
The full horology file failed on this branch and is excluded from pass counts.

## Limits

BETWEEN requires a literal or column on the left. SYMMETRIC bounds accept
literals, columns or parameters. This slice covers SQL session settings,
leaving startup protocol handling unchanged.
