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
