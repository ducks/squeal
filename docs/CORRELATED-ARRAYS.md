# Correlated ARRAY projections

Private message tracking requests the groups associated with each topic.

```sql
SELECT topics.id,
       ARRAY(SELECT group_id FROM topic_allowed_groups
             WHERE topic_allowed_groups.topic_id = topics.id) AS group_ids
FROM topics;
```

The projection accepts one inner column from a single relation and a
qualified equality with an outer column. Either side can carry the outer
key. The inner plan emits the value and its key. Each execution groups
the inner rows on first use and looks up the result for each outer row.
Repeated values and NULL elements survive in scan order. Missing matches
and NULL keys yield an empty array. SQL without ORDER BY gives no ordering
guarantee.

This uses the membership comparison types, including mixed integer widths,
and the shared 32 MiB subquery budget. The scan accepts at most 10,000
rows. Direct projection is required. Additional predicates, inner ORDER BY,
grouping, pagination, joins, arbitrary inner expressions and uncorrelated
ARRAY queries remain unsupported.

## Verification

Run from the repository root with the pinned PostgreSQL 18.7 build.

```sh
cargo build --bin squeal
python3 tests/correlated_arrays.py
python3 tests/in_subqueries.py
python3 tests/array_constructors.py
make lint test
```

The correlated ARRAY test matched 39 PostgreSQL observations including
text and binary result metadata, repeated binds, LEFT JOIN, DISTINCT
and UNION ALL. Five additional unsupported shapes returned 0A000.
The membership suite matched 32 observations. The first arm of the
captured tracking query executed on a copy of the Discourse restore
and returned zero rows. Nonempty groups are exercised separately in
the differential test.

## Arrays from row functions

A sole `unnest` target flattens an array or vector in storage order and
resets the result's lower bound to one. An integer `generate_series` scan
with a table and column alias can project scalar expressions and filter
rows against the outer query. NULL inputs and empty scans yield empty
arrays. Each series scan allows up to 10,000 rows before filtering.
The existing array size limits apply. This path excludes grouping,
sorting, joins, pagination and nested subqueries.

```sql
SELECT id, ARRAY(SELECT vals[i] FROM generate_series(1, array_length(vals, 1)) g(i)
                 WHERE modes IS NULL OR modes[i] IN ('i', 'b', 'v'))
FROM inputs;
```

Slice 604 matched eight PostgreSQL 18.7 observations and rejected a
10,001-row scan even with a false predicate. The 39 previous correlated
ARRAY observations and the array constructor suite also passed.
The unchanged `test_setup opr_sanity` run matched the procedure argument
array comparison, including its zero-row output. Three errors remain
for operator class validation and references to outer aliases `c1` and
`a1`. There is no additional upstream file pass for this change.

```sh
cargo build --bin squeal
python3 tests/array_row_functions.py
python3 tests/correlated_arrays.py
python3 tests/array_constructors.py
make lint
# Local pg_regress driver for test_setup and opr_sanity
bash /tmp/sqopr.sh target/debug/squeal
```
