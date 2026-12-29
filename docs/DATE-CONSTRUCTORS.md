# Calendar constructors and period boundaries

`make_date(integer, integer, integer)` validates month lengths, leap years,
year zero and the finite Julian day range. Negative years denote BC.
`make_time(integer, integer, double precision)` rounds seconds to the nearest
microsecond with ties to even before checking the 24-hour boundary. Both
functions return existing typed scalars and propagate NULL.

Two-argument `date_trunc` accepts decades, centuries and millennia and their
short forms. Decades count from astronomical year zero, centuries and
millennia from year one. Timestamp inputs keep their local clock. Dates
resolve to timestamps with time zone, so truncation uses local January 1
and the zone offset at that boundary. In Los Angeles this includes the
historical local mean time offset.

The lower finite UTC bound for timestamptz is now January 1, 4713 BC.
This leaves room above the timestamp minimum to render the previous local
day in Los Angeles. ISO numeric offsets followed by BC round-trip.
The upper bound remains the end of AD 11198. Other truncation periods,
intervals and explicit timezone arguments remain outside this slice.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/date_constructors.py && python3 tests/sql_differential.py --timestamptz-only && python3 tests/storage.py -k test_timestamptz'
```

All 98 constructor and truncation observations matched PostgreSQL 18.7,
including the 20 relevant statements from date.sql in UTC with ISO output
and Los Angeles with Postgres output. The timestamptz suite matched 67
statements, 177 exact wire conversations and the persistent scripts.
Seven error-phase conversations checked SQLSTATE separately. Both storage
tests passed, including recovery of the lower bound and rejection of a
corrupt instant one second earlier. This is statement-level evidence only.
