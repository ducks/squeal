# Extracting fields from timestamp instants

Slice 469 adds the full set of calendar, clock and zone fields to
`date_part` and `EXTRACT` on timestamptz. Both use the offset at the
instant in the session zone. The local date can cross the UTC input
bounds. ISO weeks use the Thursday of the local week, including on the
Sunday before Julian day zero.

Epoch is measured from 1970-01-01 UTC. Numeric extraction preserves
the requested decimal scale, while date_part returns float8. Offset
hours and minutes truncate toward zero and retain the offset's sign.
A time zone can have a historical offset with a seconds component.

For either infinity, repeating fields such as hour or month and all
three offset fields return null. Year, decade, century, millennium, ISO
year, Julian day and epoch preserve the sign of infinity. Invalid units
are diagnosed before checking for infinity.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/zoned_parts.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/timestamp_fields.py && python3 tests/date_extract.py && python3 tests/time_extract.py && python3 tests/ancient_zones.py && python3 tests/zoned_trunc.py && python3 tests/interval_fields.py'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 154 statements matched PostgreSQL 18.7 for returned row bytes,
column metadata or error fields. The comparison includes the table's
original inserts after TRUNCATE, nine unchanged field queries and two
adjacent subtraction overflow probes from `timestamptz.sql`. The
additional instants exercise five session zones, both sides of daylight
transitions, historical second-level offsets, both finite endpoints,
nulls and infinities.

These are focused comparisons. They do not cover all date/time input
spellings or establish a complete `timestamptz.sql` pass.

Strict lint passed on Rust 1.86.0 and 1.99.1. All six additional comparison scripts passed.
