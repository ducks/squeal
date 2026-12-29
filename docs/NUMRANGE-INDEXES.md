# Numeric range indexes

Ordinary B-tree indexes use the existing typed range ordering for empty,
unbounded, open and closed ranges. The planner can seek a literal key or
a constant numeric range constructor and walk the index in either direction.
For small tables, an unordered inequality can still use a sequential scan.
An unordered equality can use a bitmap and heap recheck.

Hash postings include range flags and length-delimited endpoint keys.
Each finite nonzero endpoint contributes its sign, decimal point position
and significant digits. Display scale is excluded so that probes such as
`[1.100,2.20)` find `[1.1,2.2)`. Zero has a single encoding. Infinities
and NaN have separate encodings. The executor rechecks candidate rows for
equality. PostgreSQL's operator class and family identities come from the
pinned 18.7 catalog.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/numrange_indexes.py'
TMPDIR=/tmp nix-shell --run 'make test-numeric-ranges && python3 tests/hash_indexes.py && python3 tests/hash_opclasses.py'
```

Each of two storage runs matched 144 PostgreSQL observations including
EXPLAIN, results, field types, SQLSTATEs and catalog identities. The runs
covered append WAL replay with a checkpoint interval of 1000 and preallocated
WAL with a checkpoint after each commit. The comparison exercised duplicate
and scale-equivalent keys, endpoints beyond binary64 precision, NULL, empty,
unbounded and special values, index creation before and after loading,
UPDATE, DELETE, rollback and REINDEX. It repeated lookups after process
restart. All focused numeric and range scripts passed. The existing hash
checks also matched 72 index and 38 operator class observations per layout.

This slice covers ordinary numeric range keys. It adds no new unique index
support, parameterized seeks, general range operator families or join
strategies. The comparisons are focused tests, with no new whole-file pass
or broader durability or isolation claim.
