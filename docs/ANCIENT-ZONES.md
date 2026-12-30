# Zoned timestamps at Julian day zero

Slice 452 accepts finite UTC instants from midnight on 4714-11-24 BC
through 294276-12-31 23:59:59.999999 AD. The date and timestamp types
retain their own input bounds.

The decoder allows a local day on either side of the UTC range during
conversion. For example, 4714-11-23 16:00:00-08 BC represents the first
valid instant. In Los Angeles the historical offset of -07:52:58 renders
it as 16:07:02 on November 23. Text input recognizes zone abbreviations
before the era suffix, allowing Postgres-style output to round trip.

The binary format is unchanged. The server validates UTC microseconds
at Bind and on recovery. Older binaries can reject stored instants
predating their previous lower bound. This work covers timestamp input
and output. Calendar functions and casts may still reject local values
outside the unzoned range. Fractional input beyond six digits remains
unsupported. No complete regression file pass is claimed.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal'
TMPDIR=/tmp nix-shell --run 'python3 tests/ancient_zones.py && python3 tests/extended_zones.py && python3 tests/relative_dates.py && python3 tests/timestamp_input.py && python3 tests/timestamp_at_zone.py && python3 tests/date_input_order.py && python3 tests/date_constructors.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/storage.py -k timestamptz'
TMPDIR=/tmp nix-shell --run 'python3 tests/sql_differential.py --timestamptz-only'
TMPDIR=/tmp nix-shell --run 'python3 tests/sql_differential.py --current-timestamp-only'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal timestamptz'
TMPDIR=/tmp nix-shell --run 'make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 49 boundary observations matched PostgreSQL 18.7, including the
eight unchanged boundary statements in `timestamptz.sql`. The comparison
checks column metadata, rows, command completion, SQLSTATE, message,
detail, hint and position. The clock and timestamptz suites matched 41
and 184 exact conversations respectively. Eight error conversations were
compared separately by SQLSTATE, including a binary parameter one
microsecond before the first valid instant. All 72 focused
timestamptz statements and persistent scripts matched PostgreSQL.
All 11 focused Rust tests and both recovery tests passed
for WAL and checkpoint paths, including rejection of corrupt timestamps.

The date, constructor, timestamp input, relative date, extended zone
and AT TIME ZONE comparisons passed. Strict lint passed with Rust 1.86.0
and 1.99.1.
