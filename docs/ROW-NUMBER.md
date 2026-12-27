# Row numbers over an empty window

Discourse orders and limits grouped search hits, then joins them to posts
for display. This query preserves the order of the limited input across
the join by assigning a position to each hit.

```sql
SELECT posts.*, x.row_number
FROM posts
JOIN (
  SELECT *, row_number() OVER () row_number
  FROM (
    SELECT topic_id AS id, min(post_number) AS post_number
    FROM posts
    GROUP BY topic_id
    ORDER BY topic_id DESC
    LIMIT 3
  ) xxx
) x ON x.id = posts.topic_id AND x.post_number = posts.post_number
ORDER BY x.row_number;
```

The projection returns a one-based bigint. Every SELECT counts its own
rows after filtering and grouping and before final ordering and pagination.
An outer filter can therefore leave gaps. Every execution starts again at
one. Without window ordering the input plan determines the numbering.

This slice accepts a standalone projection with an empty window and an
optional alias. Named windows, PARTITION BY, ordering inside OVER, frames,
stored view definitions and nested window expressions remain unsupported.

## Validation

With the pinned PostgreSQL 18.7 reference available, run

```sh
cargo build --bin squeal
python3 tests/row_number.py
python3 tests/derived_tables.py
make lint test
```

The row number suite matched 24 observations including type metadata,
positions after limiting and filtering, joins, SQLSTATEs and repeated
execution with changed binds. The derived table suite matched 42
observations. Native checks rejected nonempty and named windows and
persisting the window in a view definition.
