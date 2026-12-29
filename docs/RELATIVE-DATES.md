# Transaction-relative timestamptz input

Slice 432 shares the calendar decoder with timestamp input and uses the
transaction clock for relative dates. A supplied zone changes how the
wall clock is interpreted after choosing the session calendar date.
The keyword now uses the transaction instant directly. This preserves
the first occurrence of a repeated local time during a fall transition.

SQL casts, timestamptz_in and text parameters use the same context.
The decoder accepts fixed abbreviations, numeric displacements, supported
POSIX offsets and bundled zone names. Ambiguous local times and gaps use
the later instant. A supplied zone on a timestamp without time zone
remains validation-only.

The existing finite range and six-digit fractional limit still apply.
Full historical abbreviation handling, arbitrary POSIX zone rules, new
session zone settings, AT TIME ZONE and timestamps beyond the bundled
conversion limits are outside this slice.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/relative_dates.py && python3 tests/timestamp_input.py && python3 tests/sql_differential.py --current-timestamp-only'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal timestamptz::tests'
TMPDIR=/tmp nix-shell --run 'make lint'
```

All 146 zoned timestamp observations matched PostgreSQL 18.7. The script
runs the upstream opening transactions unchanged, checks stored rows for
the calendar and explicit-zone inserts, and compares input error fields.
It also exercises abbreviation overrides, an extended-protocol bind,
New York gap and overlap instants, and the five alternate zone-before-year
examples. All 86 timestamp input comparisons passed. Clock/default and
timestamptz suites matched 41 and 177 exact conversations respectively
and seven additional errors by SQLSTATE. Four focused unit tests passed,
including fixed transaction instants across Los Angeles daylight changes.
These comparisons do not establish a full timestamptz.sql pass.
Strict lint passed.
