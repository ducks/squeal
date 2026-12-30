# Multirange arrays (476)

The pinned PostgreSQL 18.7 array OIDs are 6150 for int4multirange[],
6151 for nummultirange[] and 6157 for int8multirange[]. The engine uses
the existing array parser, constructor and storage validation for these
types. Bigint multiranges with components persist their range kind beside
the canonical literal. Empty values have no bounds and retain the existing
empty encoding. Replay checks the range kind, component order and canonical
text before accepting the value.

```sh
cargo build --bin squeal
python3 tests/multirange_arrays.py
python3 tests/array_constructors.py
python3 tests/multirange_storage.py
python3 tests/int4multirange_storage.py
python3 tests/range_aggregates.py
make lint
```

All 21 comparisons per layout matched PostgreSQL, including the five
unchanged statements in the arrays of multiranges section. The test checks
metadata, rows, tags and errors. It reads back bigint, integer and numeric
bounds, empty values, NULLs and subscripts after restarting with append
and preallocated storage. A bigint range aggregate stored via CREATE TABLE
AS is also checked before and after restart.

Binary transfer of these array types, arrays of user-defined multiranges
and multiranges whose subtype is itself an array remain unsupported.
The whole upstream file still has differences.

## Catalog integration (478)

The SQL suite now queries OIDs 6150, 6151 and 6157 on both engines in text
and binary result formats. This compares catalog fields including the array
element OID and input procedure. Binary catalog fields are independent of
binary array transfer. The native inventory checks now cover 140 types,
including 123 base types. The generated type and extension caches exceeded
the previous hstore reservation with these three rows. The fixed allowance
is now 40 KiB. The existing test still checks that the charge covers the
actual generated metadata and rows.

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
```

Both inventory tests and the cache charge test passed. All 14 catalog
protocol comparisons matched, with 2,108 statements matching across
the SQL differential suite. The inventory covers a subset of pg_type.
