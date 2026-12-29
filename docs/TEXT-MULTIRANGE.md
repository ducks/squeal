# Text multiranges

Creating a C-collated text range in public now reserves a companion OID in
the same transaction. The default name replaces the first occurrence of
`range` with `multirange` or appends `_multirange`. A catalog saved before
this change can have another object in the next slot. Such ranges keep
their old identity and have no companion. The registry validates the
optional companion's owner, name and OID against other catalog entries.

The input scanner tracks quotes and escapes to find component boundaries
within the existing size limit. Each component goes through its range
codec. The constructor and casts share sorting, empty removal and
overlap/adjacency merging with range aggregation. Integer casts use the
existing discrete canonical form.

## Evidence

Run in the pinned PostgreSQL 18.7 environment.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/text_multirange.py && python3 tests/int4multirange.py && python3 tests/range_subtypes.py && python3 tests/range_aggregates.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/text_multirange.py && python3 tests/user_ranges.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal legacy_text_range_keeps_neighboring_identity'
```

The final text test matched 93 observations per layout against live
PostgreSQL, including all 64 SELECT statements preceding the unnest
section of the pinned multirangetypes.sql. It compares rows, successful
column names, error codes, messages, details and positions. Additional
checks cover text parameters and binary results by catalog OID, transaction
allocation, collisions and dropping the parent. Each layout is reopened
before the last checks (append with checkpoint 1 and preallocated with
checkpoint 1000). Existing tests matched 139 integer multirange checks,
232 aggregate checks, 110 subtype observations per layout and 41 user
range comparisons per layout.
Strict lint passed. The legacy registry unit test verified preservation of
an occupied neighboring OID and rejection of a conflicting companion.

## Limits

This slice covers expressions for newly created C-collated text ranges.
Explicit companion names, user multirange table columns, binary parameter
input, full pg_range metadata, unnest and the remaining multirange script
are outside this slice. The SQL comparison omits message ordering on
errors. For a null member of a variadic constructor Squeal emits a row
description before reporting 22004, while PostgreSQL reports 22004 before
the description. Restart checks exercise catalog recovery only.
