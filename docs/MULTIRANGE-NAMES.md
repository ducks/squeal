# Explicit multirange names

A supported custom range can specify multirange_type_name in public. The
catalog stores an optional name alongside the companion OID. Existing
records keep their derived names. Construction, pg_type, regtype, aggregate
outputs, default expressions and conflict checks use the same registered
identity. This allows multiple ranges on a subtype without making them
interchangeable.

Unqualified SQL type keywords such as int resolve to catalog names in this
option. An ordinary identifier such as int4 can name a companion in public.
The catalog checks collisions with existing types, tables, views and
installed hstore and vector types. A public type cannot share its name
with its own companion. Automatic name conflicts now include the hint
about supplying an explicit name.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_names.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/custom_multiranges.py && python3 tests/text_multirange.py && python3 tests/user_ranges.py && python3 tests/range_aggregates.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The test compares successful column labels, rows, command tags and SQLSTATE
with PostgreSQL 18.7. It includes the 15 original statements on lines
676–681 and 689–701 of multirangetypes.sql, comparing primary errors,
details, hints and positions there. Additional cases check quoted names,
rollback, aggregate result OIDs relative to pg_type, dropped types and
collisions with hstore in both creation orders. The append layout uses
checkpoint interval 1 and the preallocated layout uses interval 1000.

Both layouts passed 56 naming comparisons each. The adjacent suites passed
199 custom multirange, 93 text multirange and 41 user range comparisons
per layout and 233 aggregate checks. Strict lint passed on Rust 1.86.0 and
1.99.1.

## Remaining gaps

The test prints any RowDescription sent before an error separately. For
line 696 Squeal sends one before detecting the invalid bounds during
execution. PostgreSQL rejects that expression before RowDescription.
User range arrays are absent, so accepting the requested _textrange1
name does not exercise PostgreSQL's implicit array rename. Companion
ownership, array privileges and creation outside public remain open.
This is focused SQL and restart evidence, with no whole-file pass claim.
