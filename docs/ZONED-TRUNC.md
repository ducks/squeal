# Calendar truncation and fixed bins for instants

Slice 460 adds three-argument `date_trunc` for timestamps with time zone.
The third argument determines the local calendar used for truncation.
The session zone still determines how the resulting instant is displayed.

For calendar units starting at a day, the engine resolves the offset at
the new local midnight. For smaller units, it keeps the original offset
so the first and second occurrences of a repeated hour remain distinct.
An intermediate wall clock can cross a timestamp boundary when the
resulting instant remains in range.

The session zone's historical abbreviations take priority over the
configured abbreviation table. Fixed abbreviations use a constant
displacement. Variable abbreviations such as VET use their underlying
zone's rules. Zone lookup occurs before checking the unit or returning
an infinite instant. Null arguments short-circuit the operation.

The `date_bin` overload for timestamptz uses the same checked fixed-width
calculation as timestamp. The origin and source are instants. Date and
timestamp inputs that require conversion to timestamptz use the session
zone. A numeric positive displacement can follow an ISO date directly,
as in the midnight origin `2001-01-01+11`.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/zoned_trunc.py'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
TMPDIR=/tmp nix-shell --run 'python3 tests/timestamp_bins.py && python3 tests/date_constructors.py && python3 tests/timestamp_input.py && python3 tests/timestamp_at_zone.py && python3 tests/extended_zones.py && python3 tests/ancient_zones.py && python3 tests/relative_dates.py && python3 tests/timezone_views.py'
```

All 115 observations matched PostgreSQL 18.7. They include the 22 unchanged
`date_trunc` and `date_bin` SELECT statements from `timestamptz.sql`,
including both multi-row comparisons and the overflow cases. Further
checks cover dynamic zone columns, prepared parameters, the repeated hour
in New York, a midnight transition in São Paulo, historical abbreviations,
infinities, nulls and invalid units. Successful results compare column names,
types, modifiers, rows and command tags. Errors compare SQLSTATE, message,
detail, hint and position. Squeal may send a row description before an
execution error that PostgreSQL reports during planning.

Strict lint passed on Rust 1.86.0 and 1.99.1. The eight additional scripts
passed their timestamp, calendar, time zone and input checks. This is
focused evidence. It establishes no whole-file pass. Arbitrary POSIX rule
strings and complete PostgreSQL overload resolution remain outside this
slice.
