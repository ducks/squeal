# Timestamp zone conversion

Slice 437 implements timestamp and timestamptz overloads of
`AT TIME ZONE`, `AT LOCAL` and `timezone()`. A timestamp represents a wall
clock in the selected zone and converts to an instant. The inverse
operation uses the offset at the supplied instant. Unknown timestamp
literals and dates coerce to timestamptz in the session context.

The conversion uses pinned TZif records for named zones and the active
abbreviation settings for fixed displacements. A dynamic abbreviation
uses its historical meaning at the candidate instant. That distinction
matters when a wall time falls in a gap during an offset change. The same
lookup supports timestamp input with dynamic abbreviations. Numeric text
zones use POSIX signs, while interval zones count seconds east of UTC.

## Coverage and limits

The live comparison includes the three opening zone expressions from
`timestamptz.sql` and 80 unchanged Moscow and MSK queries covering both
sides of the 2011 gap and the 2014 overlap. It also checks typed bind
parameters, zone columns, session-local conversions, chained conversions,
nulls, infinities and invalid intervals. It compares rows, command tags,
column names, types and modifiers for successful queries. On errors it
checks SQLSTATE, message, detail, position and hint. For constant zone
errors Squeal can emit a row description before execution where PostgreSQL
fails during planning.

The existing session zone selection and finite timestamp ranges still
apply. Named zone conversions are limited by the bundled TZif reader's
civil range. Numeric text offsets use the supported clock displacement
syntax. Arbitrary POSIX rules and complete historical abbreviation
coverage remain open. Top-level VALUES, expanded session zone support
and make_timestamptz are separate work. These checks establish focused
coverage only, with no whole-script pass claimed.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/timestamp_at_zone.py && python3 tests/relative_dates.py && python3 tests/timestamp_input.py && python3 tests/timetz.py && make lint'
```

All 134 zone conversion observations matched PostgreSQL 18.7 under the
checks above. Existing comparisons passed for 146 relative and zoned
timestamps, 86 timestamp inputs, 98 timetz queries, nine wire
conversations and a restart. Strict lint passed.

## Rust 1.86 compatibility (444)

Timestamp and timetz conversions share an optional zone argument check.
The original let chain did not compile on Rust 1.86. With the shared check,
both lint runs, 134 timestamp conversions, 98 timetz comparisons, nine wire
conversations and the restart check passed. Zone coverage is unchanged.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_at_zone.py && python3 tests/timetz.py && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=/home/ducks/dev/squeal/target/previous make lint'
```
