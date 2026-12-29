# Ordered array, bit and text ranges

Slice 418 binds user range types over `int4[]` and `varbit` to the
corresponding native array and varying bit codecs. Array ordering
compares elements first, with null elements last, then shape and lower
bounds. Bit strings retain their length. Neither subtype has successor
canonicalization. The serialized range must still fit the 64 KiB range
input budget after quoting and expansion.

The two new kinds and existing C-collated text ranges support ordinary
B-tree indexes, including explicit `range_ops`, index maintenance,
bounded scans, ordering and EXPLAIN. Hash indexes for these user types
remain unsupported. The existing integer array subtype is specifically
`int4[]`. Other arrays and arrays of user range types are outside this
slice.

`EXCEPT` and `EXCEPT ALL` use sorted row subtraction under the same arm,
input row and byte limits as a materialized UNION. Sorting permits set
difference for ranges without hash support. The distinct form collapses
left duplicates. The ALL form consumes one matching right row per left
row, including rows containing NULL. Operand types resolve pairwise and
global ordering and pagination apply after the set operations. INTERSECT
and recursive EXCEPT terms remain unsupported.

## Checks

The tests use a pinned PostgreSQL 18.7 reference under `.cache/reference`.
They run the array, varying bit and C-collated text table probes from
`rangetypes.sql` alongside additional checks for input errors, bound
ordering, binary I/O, repeated and NULL rows, EXPLAIN and updates.
Both storage runs include restart. The append layout uses a checkpoint
interval of one and the preallocated layout uses 1000.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/range_subtypes.py && python3 tests/user_ranges.py && python3 tests/union.py && python3 tests/numrange_indexes.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
```

All 110 subtype observations per layout matched PostgreSQL. Squeal also
rejected oversized canonical values and unsupported boolean arrays. The
neighboring tests matched 41 user range checks per layout, 79 UNION
checks and 144 numeric range index observations per layout. These are
focused comparisons without whole-script credit.
Strict Clippy across all targets, formatting and repository checks passed.
