# Zoned timestamp series and arithmetic

Slice 490 adds the timestamp with time zone overloads of `generate_series`,
`date_add` and `date_subtract`. The session zone controls timestamp input
and display. An explicit zone changes the calendar used for arithmetic.
Months and days advance in local time, then the remaining microseconds
advance the instant. A day and 24 hours can therefore end at different
instants. A lateral series resolves its zone once per input row.

The differential test reads the series and arithmetic block of the pinned
PostgreSQL 18.7 `timestamptz.sql` unchanged. Additional cases cover the spring
gap and autumn fold in New York, Sydney daylight saving, month end, mixed
endpoint types, invalid zones, strict nulls, infinity, lateral expressions
and extended protocol parameter inference. It compares ordered results,
successful result metadata, command tags, parameter types and error fields.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/zoned_series.py && python3 tests/timestamp_series.py && python3 tests/numeric_series.py && python3 tests/integer_series.py && python3 tests/zoned_trunc.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 63 zoned series and arithmetic observations matched PostgreSQL.
The native checks rejected two unbounded scans at the row cap and an
invalid four-argument integer call. The related suites matched 29 timestamp,
30 numeric and 15 integer series observations and 115 zoned truncation
and bin observations. Both Rust 1.86 and 1.99.1 lint runs passed.

The existing limits on generated rows, buffered bytes and nonstreaming
plans still apply. Invalid signatures can have generic diagnostics. These
checks cover a subset of zones and transitions and do not establish a
whole-script pass.
