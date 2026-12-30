# Type and support routine metadata

Slice 505 adds eleven layout and procedure fields to pg_type. It appends
the fields to preserve existing column slots and maps their attribute
numbers for privilege checks. The refcursor type shares the text input
routine. The legacy txid_snapshot input routine reports its pg_snapshot
implementation. Built-in ranges expose their canonical and multirange
links and user ranges derive their companion OID from the registry.
TOAST relations report the heap access method.

The generator reads catalog descriptors from a fresh pinned PostgreSQL
18.7 cluster. It does not read regression results. The checked-in tables
supply layouts for built-in types and identities and signatures for 288
support routines. Squeal still selects the pg_type inventory from its
executable input types. Looking up a support routine in pg_proc or
regproc does not add a SQL implementation. User-defined enum, domain,
composite, range and array metadata comes from the registry.

## Verification

Regenerate the checked-in Rust descriptors with the following command.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/type_metadata.py --write'
```

The differential test compares ordered rows and result metadata. It
creates a composite, enum, domains and a range on both servers before
running 52 selected, unchanged SELECTs from type_sanity.sql. It also
checks layouts for all 141 advertised built-in types and the linked
routine descriptors. The existing type discovery check now batches its
full inventory within the parser's 128-element IN bound.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/type_metadata.py'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/type_discovery.py && python3 tests/type_sanity.py && python3 tests/type_visibility.py && python3 tests/collation_catalog.py && python3 tests/comma_equijoin.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal catalog'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The metadata generator reproduced the checked-in descriptors. All 72
focused comparisons matched PostgreSQL, as did discovery across all 141
types, 33 visibility observations, 15 collation comparisons and 10 comma
join observations. The 48 catalog unit tests passed before the final
txid_snapshot implementation name correction. The final build passed both
Rust 1.86 and 1.99.1 lint checks and the live suites above.

## Open gaps

This slice does not qualify the whole script. Separate probes of lines
63, 73 and 208 exposed a correlated NOT EXISTS binding error, 15 missing
array type rows and a three-way comma join exceeding the row limit.
The script also needs implicit composite row types for relations, further
pg_attribute and pg_class fields, a regression C routine and broader
aclitem and regtype array support. Extension layouts and user-defined
types without allocated support procedure OIDs remain partial.

## Procedure lookup (511)

The merged unit suite initially treated boolout as an unknown function.
The pinned pg_proc.dat registers it at OID 1243. The inventory test now
checks lookup in both directions and still rejects a missing function.
This changes only unit expectations. Run
`make lint && RUST_MIN_STACK=8388608 make test`.
All 490 active Rust and 26 Python unit tests passed, with six Rust tests
ignored. The catalog exposes support function identities independently
of whether each function is callable.
