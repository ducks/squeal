# Ordinary btree indexes on lower

Slice 011b103 supports ordinary keys such as `lower(email)` and
`lower((email)::text)` for direct text and varchar columns. The captured
dump uses the latter form for email login codes at line 34788.

Each transformed key records a flag with its direction and NULL placement.
Legacy order records default to an untransformed column. The comparator
folds ASCII bytes while comparing UTF-8 strings in the pinned C locale.
Equal keys fall through to later keys and then row position. INCLUDE
payloads retain the original values. The catalog charges the stored key
options and matching positions. No folded copy of the rows is retained.

The scope excludes computed arguments, casts from other types, arbitrary
functions, locale-specific case mappings and planner scans.

## Reproduce

Run in the project Nix shell with the PostgreSQL 18.7 reference installed.

```sh
cargo build --bin squeal
make lint test
python3 tests/lower_ordinary.py
```

The live test compares four sets of persisted positions against PostgreSQL
ORDER BY with the insertion position as a tie breaker. It checks generated
names, repeated expressions, mixed-case and non-ASCII inputs, partial
indexes, included values, explicit NULL placement, prepared DDL, fragmented
COPY and inserts after restart. It reads both append WAL and preallocated
checkpoint state. Six checksummed mutations of checkpoint and WAL delta
records fail startup for an invalid type, lost lower flag or invalid order.

The slice adds no upstream regression credit. Strict dump replay is a
separate integration check.

## Scalar expressions

Slice 011b146 also supports lower(text) in projections, filters and
ordering. It uses the same C-locale ASCII folding as the index keys.
Range lower bounds and alternate collations remain outside this slice.

Run `cargo build --bin squeal && python3 tests/lower_text.py` in the Nix
shell. All 15 observations matched PostgreSQL 18.7, including non-ASCII
characters, NULLs, prepared parameters and the theme ordering query.
Both ordinary index tests in `python3 tests/lower_ordinary.py` passed.
