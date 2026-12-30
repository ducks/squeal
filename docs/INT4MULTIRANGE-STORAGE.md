# Integer multirange storage and GiST

Integer multiranges now hold sorted, nonempty and disjoint int4range
components. Component ordering compares integer bounds, so 2 precedes
10. SQL input and constructors normalize overlaps and adjacent ranges.
Checkpoints and WAL serialize one bounded canonical literal. Recovery
parses it and rejects differences from the canonical representation.

The GiST key is the pair of outside endpoints. This is a lossy key for a
multirange with gaps. Every candidate is checked against the original row,
including bitmap scans. A scan cannot reconstruct the full value from
the index. A null input matches no predicate. Scalar containment tests
the original endpoints directly, including the maximum int4 value.
SP-GiST, exclusion constraints, index-only scans and binary input parameters
for integer multiranges remain open.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/int4multirange_storage.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/int4multirange.py && python3 tests/gist_ranges.py && python3 tests/multirange_unnest.py && python3 tests/hash_functions.py && python3 tests/range_aggregates.py && python3 tests/multirange_storage.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal int4multirange_storage_checks_canonical_text'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The first 90 comparisons execute the unchanged GiST section of
multirangetypes.sql (lines 434–537) on both servers, including all 3,700
rows from generate_series and the sequential and indexed probes. The test
compares command tags, SQLSTATEs, column names, type OIDs, modifiers and
rows. Separate tests cover CTAS, defaults, rollback, mutation, index
rebuilds, a GiST EXPLAIN, typed text parameters and binary results. They
reopen append storage with a checkpoint interval of 1000 and preallocated
storage with a checkpoint interval of 1.

Both layouts passed 435 observations each, including 47 extra predicates
per access path before and after reopening the database. Rust 1.86.0 and
1.99.1 passed strict lint. The canonical recovery unit test passed. Existing
suites matched 139 integer multirange, 695 integer range index, 344
multirange expansion, 83 hash and 232 range aggregate checks, along with
212 numeric multirange storage observations per layout. The aggregate
suite now checks unsupported int8multirange CTAS while the new test
checks int4multirange CTAS positively.

## Reference discrepancy

On a separate table with gaps, the PostgreSQL 18.7 sequential scan and its
GiST and bitmap scans disagreed on two containment probes. Both indexed
paths omitted the equal value for each of the following predicates.

```sql
m <@ '{(,1),[4,)}'::int4multirange
m <@ '{[1,2),[9,10)}'::int4multirange
```

The test prints these PostgreSQL differences and checks all three Squeal
access paths against PostgreSQL's sequential results for the extra probes.
It preserves all rows and compares the pinned queries in their original
scan modes. This is focused compatibility and restart evidence. It does
not qualify a complete upstream file or general crash safety.
