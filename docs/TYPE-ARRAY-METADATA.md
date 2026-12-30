# Array and record catalog identities

Slice 513 supplements the executable input registry with identities for
the missing arrays, internal statistics and index types, built-in
multiranges and bootstrap composites. The checked-in descriptors come
from the pinned PostgreSQL 18.7 catalog. Only arrays with a known
element enter pg_type. pg_class.reltype points back to the four bootstrap
row types and to explicitly created composites. Composite DDL invalidates
the relation catalog cache.

A newly created range reserves its own array OID in addition to the
multirange and its array. The extra identity uses the same transactional
allocator and stored catalog validation. Older serialized definitions
without that optional field retain their previous identities. They do
not gain an array on load.
A manually named companion may displace a range array. That array
keeps its OID and stores its new name. The new companion array receives
a numeric suffix when its default name is taken.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/type_metadata.py --write'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/type_metadata.py && python3 tests/custom_multirange_arrays.py && python3 tests/type_sanity.py && python3 tests/type_discovery.py && python3 tests/type_visibility.py && python3 tests/multirange_names.py && python3 tests/collation_catalog.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal catalog'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

## Scope

Type metadata and regtype lookup do not enable arbitrary input functions
or array value codecs. Other implicit table row types remain outside this
slice. The live comparisons select individual statements and do not
qualify the full upstream script. Correlated subqueries and three-way
comma joins are tracked separately.

## Results

The live checks covered 181 built-in type identities and 295 support
routines, 79 sanity observations, 34 visibility observations and 15
collation comparisons. Both layouts matched for range and multirange
array links and naming across recovery. Both lints passed. One invalid range error still sends RowDescription
before the error, which this diagnostic comparison excludes.
The catalog unit filter passed 48 tests before the final array naming
adjustment. Its behavior was checked afterward against the live server.
