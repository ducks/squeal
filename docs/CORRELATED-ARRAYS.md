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
