# Extended zoned timestamps

Slice 446 supports finite UTC instants from 4713-01-01 BC through
294276-12-31 23:59:59.999999 AD. The eight-byte representation is unchanged.
Recovery rejects the exclusive upper bound in both checkpoints and WAL.
An earlier binary can reject valid rows written beyond its former limit.

For years starting in 2800, offset lookup uses the equivalent year in
2400–2799. This preserves weekdays and leap years under the recurring TZif
footer rules. Local input restores the skipped 400-year cycles after
resolving transitions. Zoned output formats the actual calendar date,
including the next local day when a positive offset crosses the UTC
ceiling. Converting that result to a timestamp outside its input range
raises an error.

Session settings accept slash-separated regional names from the pinned
inventory. A historical abbreviation in the selected zone takes precedence
over the default abbreviation table for timestamp input and AT TIME ZONE.
For example, Montevideo's historical MMT differs from the default MMT.
The parser distinguishes six-digit years from compact times and accepts
longer undelimited year-month-day fields.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/extended_zones.py && make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal timestamptz'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'python3 tests/extended_zones.py && python3 tests/relative_dates.py && python3 tests/timestamp_input.py && python3 tests/timestamp_at_zone.py && python3 tests/time_zones.py && python3 tests/timetz.py && python3 tests/timezone_views.py && python3 tests/fixed_timezone.py && python3 tests/date_input_order.py && python3 tests/settings_wire.py && python3 tests/storage.py -k timestamptz && python3 tests/sql_differential.py --current-timestamp-only'
```

The 88 observations matched PostgreSQL 18.7, including column metadata,
rows, completion and diagnostics. The comparison includes unchanged
Helsinki, historical abbreviation, long-year and Moscow statements from
`timestamptz.sql`, plus native recovery followed by redisplay in Helsinki.

Strict lint passed with Rust 1.86.0 and 1.99.1. The existing date, zone
and time inputs, AT TIME ZONE and zone view comparisons passed, including
nine timetz wire conversations and restart. The clock and timestamptz
suites matched 41 and 176 exact conversations respectively and compared
seven additional errors by SQLSTATE. All 19 settings tests and both
timestamptz storage tests passed. All ten focused Rust tests passed.

## Limits

The lower UTC limit and six-digit fractional input limit remain. Session
zones do not accept arbitrary POSIX rule strings. The historical lookup
covers alphabetic abbreviations in the pinned data. Time-only input with
an explicit zone retains its own restricted grammar. Other constructor,
extraction and formatting gaps remain in `timestamptz.sql`. No complete
upstream pass is claimed.
