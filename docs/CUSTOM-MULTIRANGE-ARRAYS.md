# Arrays of custom multiranges (484)

New ranges with a companion now reserve three distinct identities for the
range, multirange and multirange array. The array catalog row points to the
multirange element. The array resolves through the type registry, so the
engine can validate stored columns against the specific range definition.
A dependent array column prevents dropping the owning type.

```sh
cargo build --bin squeal
python3 tests/custom_multirange_arrays.py
python3 tests/multirange_names.py
python3 tests/custom_multiranges.py
make lint
```

Both append and preallocated storage passed 18 PostgreSQL 18.7 comparisons
for integer and text subtypes, including reads after restart. Results use
text casts to avoid comparing independently assigned OIDs. The catalog join
checks the actual element relationship. Both layouts rejected a dependent
drop with SQLSTATE 2BP01. The naming and multirange suites passed 56 and
199 checks per layout.

Previously stored ranges keep their identities and lack the new array
unless recreated. Binary transfer of multirange arrays, automatic renaming
of conflicting array types and arrays of custom single ranges remain open.
