# Multicolumn BRIN Bloom indexes

Slice 663 adds page-based BRIN indexes with explicit Bloom operator
classes on up to 32 columns. Each range has a separate filter per key.
The index records NULL membership separately and allocates the bitmap
when the first non-NULL value arrives. Filter sizes use the estimated
distinct count, pages per range and target false positive rate. A negative
distinct count means a fraction of maximum tuple capacity. The defaults
are -0.1 and 0.01. Each non-NULL value sets bits using two components of
a deterministic hash. Comparison keys normalize cases such as equivalent
numeric scales, floating-point zeros and trailing blank padding.

The planner can choose a bitmap scan for same-type equality against
a literal and for null tests. Every candidate tuple passes through the
original predicate. Unsummarized groups are always candidates. Appends
stage filter changes within a memory budget. UPDATE and DELETE rebuild
filters for live heap locations. Recovery reconstructs expected bitmaps
and validates stored NULL flags, key metadata and the filter bytes.

## Verification

Use the pinned reference installation under .cache, the Nix shell and
the [focused diagnostic script](BRIN-INTEGERS.md) from slice 655.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make test-brin
bash /tmp/brin655.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal brin
```

Lint and all four BRIN tests passed.
All 67 new comparisons matched PostgreSQL in both WAL layouts. They
cover valid and invalid options, plan selection, catalogs, 23 columns
across two indexes, writes and restart. The prior 30 timestamp,
47 integer and 51 maintenance comparisons also passed. The operator
class metadata was checked against the pinned server with this query.

```sql
SELECT oid, opcname, opcintype FROM pg_opclass
WHERE opcname LIKE '%_bloom_ops' AND opcmethod=3580 ORDER BY oid;
```

Counting changed lines with the same diagnostic as slice 660, brin_bloom
fell from 82 to 20, brin from 111 to 109 and brin_multi from 219 to
185. Only test_setup passed. The brin_multi parser now reports unknown
operator classes. Its minmax-multi indexes remain unsupported.

## Limits

A Bloom index requires a supported explicit Bloom class on every column.
Mixed minmax and Bloom indexes, TID Bloom keys, custom operator classes
and PostgreSQL physical filter storage remain outside scope. The native
implementation caps individual filters at 8,144 bytes and tracks the
existing 32 MiB memory budget. Unsupported input expressions and
procedural verification loops still prevent a brin_bloom pass.
