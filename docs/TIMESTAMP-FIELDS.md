# Timestamp fields

Slice 406 implements `EXTRACT` and `date_part` for timestamps without time zone.
The binder also routes timestamp `EXTRACT(EPOCH ...)` through the temporal
field evaluator. The two functions return numeric and double precision,
respectively. Dates share the calendar and unit rules. Dividing timestamps
into days and a nonnegative time of day keeps pre-2000 values on the right
calendar day.

Fractional seconds retain six places and milliseconds retain three in
numeric output. Fractional Julian days use decimal division for `EXTRACT`
and floating-point seconds for `date_part`. Existing numeric and floating
`round` overloads handle the respective noon ties.

The two epoch paths diverge at 9223372036854775807 Unix microseconds.
PostgreSQL 18.7 uses decimal division and then rounds to scale six for
`EXTRACT` in that range. At the upper finite timestamp, the reference
returns `9224318016000.000000`. The floating path converts the timestamp
to double before adding the offset. Tests cover one microsecond before,
at and after the switch.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_fields.py && python3 tests/date_extract.py && python3 tests/time_extract.py && python3 tests/timetz.py && cargo fmt --check'
```

All 100 timestamp statements matched the pinned PostgreSQL 18.7 server.
They include the eight field queries from `timestamp.sql` against a test-owned
table with NULL, infinities, BC, ISO week transitions and fractional times.
The checks compare names, types, modifiers, formats, row values and error
diagnostics. The 178 date and 55 time observations also matched, as did 98
timetz comparisons, nine wire conversations and a restart. Formatting passed.

This is differential evidence only. The full upstream table population,
timestamp input, timezone conversion, truncation and arithmetic are outside
the slice. It makes no full-file compatibility or durability claim.
