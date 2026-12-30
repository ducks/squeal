# Formatting timestamps in the session zone

Slice 474 extends `to_char` to timestamptz. Calendar fields use local
time at the input instant. TZ and tz show the abbreviation, TZH and TZM
show signed hours and unsigned minutes, and OF includes minutes for
offsets with a fractional hour. The calendar formatter accepts local
dates on either side of the UTC input bounds. Infinite timestamps yield
null.

Session settings of the form `[+-]HH:MM` use POSIX signs. For example,
`SET timezone = '00:30'` gives an eastward displacement of −30 minutes
and an empty abbreviation. SHOW preserves the original sign including
signed zero. Existing numeric settings count hours east of UTC.

Timestamp input with a zone now uses the existing microsecond rounding
path for fractional seconds longer than six digits. Rounding can carry
into the next day. Declared precision remains limited to 0 through 6.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/zoned_format.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/timestamp_format.py && python3 tests/fixed_timezone.py && python3 tests/sql_differential.py --timestamptz-only && python3 tests/timestamp_input.py && python3 tests/zoned_parts.py && python3 tests/time_zones.py && python3 tests/timetz.py'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 189 statements matched PostgreSQL 18.7 on returned column metadata
and row bytes or error fields. They include the 50 unchanged statements
from the TO_CHAR block in `timestamptz.sql`, plus fixture setup,
transitions, historical offsets, signed zeros, both finite endpoints,
infinities and fractional carry. The seven related scripts passed.
The timestamptz differential counts eight SQLSTATE comparisons separately
and tests Squeal's range and precision limits independently.
Strict lint passed on Rust 1.86.0 and 1.99.1.

## Remaining limits

The new session offset parser accepts two digits each for hours and
minutes through 15:59. It does not implement general POSIX zone rules
or the full PostgreSQL time zone grammar. These checks cover part of
`timestamptz.sql` and do not establish a whole-script pass.
