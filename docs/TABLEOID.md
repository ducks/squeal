# Physical table OIDs in inherited scans

Single-table scans can use tableoid when projecting, filtering, grouping
and ordering rows. The planner adds a hidden OID slot only when requested.
Each row receives the catalog identity of the heap that supplied it, even
when its visible columns use an ancestor's order. Wildcards omit the OID.
ONLY excludes descendants. A derived table must project the identity for
a caller to access it.

The row projection is shared with [FULL JOIN USING](JOIN-TABLEOID.md).
Other joins, combining tableoid with tuple identity columns and table
sampling remain outside this slice.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && cargo build --bin squeal && python3 tests/tableoid.py'
TMPDIR=/tmp nix-shell --run 'for t in join_tableoid inherited_scans group_by ctid predicate_plans; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; make lint'
```

On both WAL layouts all 39 focused observations matched PostgreSQL 18.7,
including GROUP BY ordinal and column forms, regclass ordering, aliases,
NULL tests, empty and populated partitions, inherited rows, restart and a
10,000-row aggregate. The existing 14 full join, 86 inherited scan and
98 grouping comparisons also passed, along with 31 CTID and 77 predicate
checks per layout and lint. This covers the grouping operations used in
copy.sql without claiming a full-file pass.
