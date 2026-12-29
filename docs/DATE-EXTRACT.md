# Date field extraction

Slice 394 adds date extraction for the fourteen calendar and epoch fields in
PostgreSQL 18.7's `date.sql`. Numeric `EXTRACT` uses the full range of dates.
ISO weeks follow the year of the week's Thursday. Historical years, centuries
and millennia have no zero, while decades use the astronomical year rounded
down to a multiple of ten and divided by ten.

For infinite dates, repeating fields such as the day of the week yield NULL.
Year, ISO year, decade, century, millennium, Julian day and epoch yield signed
infinity. Recognized time fields raise 0A000 and unknown units raise 22023.
The separate `date_part(text, date)` overload returns double precision and
honors the reference's midnight timestamp cast, including its narrower range.
The existing timestamptz path continues to limit extraction to its supported
local calendar fields so it cannot silently discard a clock component.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/date_extract.py && python3 tests/time_extract.py && python3 tests/timetz.py && cargo fmt --check'
TMPDIR=/tmp nix-shell --run 'make test-sql'
```

The date comparison matched PostgreSQL 18.7 on 174 statements, including the
68 literal EXTRACT queries from the pinned date script. It checks successful
wire frames and diagnostic code, message, detail, position and hint on errors.
Additional cases cover dates near ISO year transitions, BC, leap days, finite
limits, aliases, invalid fields, NULLs and per-row units. The existing 55 time
observations, 98 timetz comparisons, nine wire conversations and timetz
restart check also passed. Formatting passed. The broader SQL suite matched
2,098 statements and passed its protocol checks and scripts.

[Date input](DATE.md) provides CURRENT_DATE, session ordering and day counts.
[Calendar functions](DATE-CONSTRUCTORS.md) cover constructors and truncation.
These differential checks give no whole-file compatibility credit.

Field names are clipped to 63 bytes at a UTF-8 boundary. The compatible
implementation avoids the newer floor_char_boundary API. Four more probes put
a three-byte code point across the boundary. All 178 extraction comparisons
matched. The earlier Rust 1.86 toolchain passed lint.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/date_extract.py'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```
