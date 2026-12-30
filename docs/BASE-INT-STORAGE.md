# Tables with int4-backed base types

A base column requires a completed int4 layout. The base catalog already
validates both I/O routines against their shell, layout and strict
immutable signatures. Column metadata retains the type OID. Heap width
and overflow calculations use four bytes. RowDescription consults the
result catalog snapshot for simple queries and the session type registry
for extended descriptions. The comparisons check OID and width. Squeal
still reports zero for source relation and attribute numbers.

The binary casts still require explicit registration. Signed bounds are
enforced by the int4 input routine and rechecked during recovery. The
pg_depend view exposes table column dependencies. DROP TYPE refuses to
remove a referenced type. DROP TYPE CASCADE with live base columns fails
explicitly because cascading column removal is unsupported.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/base_int_storage.py && python3 tests/create_cast.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The test uses the original type, I/O, cast, table and insert statements
from expressions.sql. It compares selected statements with PostgreSQL
18.7. The hash operator class, equality routines and IN tests belong to
separate slices. This adds no table support for text and int8 layouts.

Both append and preallocated layouts matched 33 storage observations
and 46 existing cast observations with
`TMPDIR=/tmp nix-shell --run 'python3 tests/base_int_storage.py && python3 tests/create_cast.py'`.
Checks include rollback, CTAS, boundary input, failed multirow inserts,
the pg_depend and pg_attribute rows, statement and portal descriptions,
and projection after restart. Recovery rejected two independently
checksummed checkpoint changes containing an out-of-range integer and
a text value in a base column.
Both lint runs passed.
