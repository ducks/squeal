# Constructing timestamps in a time zone

Slice 489 implements the six and seven argument forms of
`make_timestamptz`. The constructor validates the local date and time
with the same checks as `make_timestamp`, then converts the result to a
UTC instant. Omitting the zone uses the session zone. Explicit null
arguments propagate null.

Signed numeric input counts seconds east of UTC. It accepts compact
hours and minutes and colon-delimited fields including empty minute
or second components. Hours are bounded at 15, minutes and seconds at
59. An unsigned digit prefix produces PostgreSQL's invalid parameter
error and hint. Named zones use the existing abbreviation and regional
rules. POSIX strings can also supply daylight transition rules, with
the PostgreSQL default of M3.2.0 and M11.1.0 when dates are omitted.
Named and POSIX conversions share the later-instant choice at local
clock gaps and overlaps. The final timestamp must fit UTC bounds.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/zoned_constructor.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/timestamp_bins.py && python3 tests/timestamp_at_zone.py && python3 tests/zoned_trunc.py && python3 tests/extended_zones.py && python3 tests/timezone_views.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 174 comparisons passed against PostgreSQL 18.7. They include the
21 unchanged constructor queries in timestamptz.sql, including the
15-row tzs CTE, historical local mean time, Moscow's 2014 transition
and midnight rollover. Additional cases cover fractional seconds,
daylight transitions in both directions, nulls, BC dates, long UTF-8
zone names, invalid fields and both finite boundaries. Checks compare
successful result metadata and row bytes or SQLSTATE, message, detail,
position and hint on errors.
The five related suites passed 70, 134, 115, 88 and 94 observations
respectively. Strict lint passed on Rust 1.86.0 and 1.99.1.

## Remaining limits

POSIX support is bounded by the Jiff parser. The numeric parser covers
ASCII digits and colon fields, with no general whitespace or nested sign
grammar. These comparisons do not establish a whole timestamptz.sql
pass or full protocol error timing parity.
