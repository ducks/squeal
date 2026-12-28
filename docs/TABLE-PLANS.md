# Single-table execution plans

Simple-query `EXPLAIN (COSTS OFF)` and SELECT use the same plan for plain
table projections, comparisons and ordering. An analyzed relation estimated
below 128 rows uses sequential access. Otherwise the planner prefers
integer equality restrictions, then range restrictions and matching order.
This heuristic can choose different strategies from PostgreSQL.

A default-order B-tree supplies its persisted row positions. The scan uses
binary searches on the first integer column and can walk the matching span
in either direction. Bounds exclude NULL. A matching single-column ORDER BY
avoids the sort, so LIMIT can stop the walk early. Other filters are applied
to candidates before projection.

Single-column integer primary keys build a sorted key and row-position cache
on first access. EXPLAIN leaves it unbuilt. The cache belongs to the immutable
row snapshot, is discarded on append and is never serialized. A changed
primary key uses its own column. A covering primary-key query can project
cached keys directly. This optimization applies when no other columns are
needed for output, filters or ordering.

Partial, expression, nondefault-order and deferred indexes stay outside
this path. Bitmap scans, cost output, ANALYZE as an EXPLAIN option, joins,
grouping and extended-protocol EXPLAIN are unsupported. Other SELECT shapes
retain the general executor.

## Verification

Run `make lint test` and `cargo build --bin squeal`. The command
`python3 tests/table_plans.py` matched PostgreSQL 18.7 on 62 observations
per storage layout, including changes before and after ANALYZE, rollback,
writes and restart. Additional checks used `python3 tests/explain_series.py`,
`python3 tests/primary_keys.py`, `python3 tests/inheritance.py` and
`python3 tests/catalog_oid_indexes.py`.

The following standalone probe ran each file on a fresh Squeal regression
database using the pinned build under PG, with the data directory exposed
through `--copy-from-dir` for the B-tree fixture.

```sh
src="$PG/postgresql-18.7/src/test/regress"
"$PG/build/src/test/regress/pg_regress" --bindir="$PG/install/bin" \
    --inputdir="$src" --expecteddir="$src" --outputdir="$PWD" \
    --dlpath="$PG/build/src/test/regress" --host=127.0.0.1 --port="$PORT" \
    --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing "$TEST"
```

The unchanged pg_lsn, oid, delete, copyselect and name probes passed.
The btree_index probe failed. Its first differences are explicit operator
classes on CREATE INDEX. Other gaps include row comparisons, planner
settings and absent shared setup tables in the isolated database.
