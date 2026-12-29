# Last visible post number

MAX accepts smallint, integer and bigint expressions and preserves the
input width. It skips NULLs and returns NULL when no values contribute.
The first non-NULL input initializes the maximum, including for groups
with only negative values. MAX shares the [COUNT](COUNT.md) and SUM
grouping and ordering rules. [Numeric aggregates](NUMERIC-AGGREGATES.md)
add decimal support. At the time of this slice, noninteger inputs, wrapped aggregates,
aggregate views and window functions were unsupported.

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
make lint test
cargo build --bin squeal && python3 tests/sum.py
```

The probe matched 57 aggregate observations, including the filtered
post query, signed widths, negative and empty inputs, grouping, errors
and prepared binary output.

Using the [development setup](TAG-VISIBILITY.md), GET /latest.json
returned 200 with topic IDs 5, 10 and 8. GET /t/5.json passed the count
and maximum queries. It returned 500 with a syntax error in the next
query, which computes post ages. The [interval epoch slice](INTERVAL-EPOCH.md)
subsequently fixed this query.

```sql
SELECT "posts"."id",
       (EXTRACT(EPOCH FROM CURRENT_TIMESTAMP - posts.created_at) / 86400)::INT AS days_ago
FROM "posts"
WHERE "posts"."deleted_at" IS NULL AND "posts"."topic_id" = 5
  AND "posts"."post_type" IN (1, 2, 3)
ORDER BY "posts"."sort_order" ASC
```

The COUNT branch passed 2,074 SQL differential statements. With integer
MAX added, lint, 423 Rust tests (six ignored), 24 Python unit tests and
55 wire tests passed. Both populated tag suites passed on both WAL layouts.

```sh
make test-tag-counts test-tag-visibility test-wire test-extended-wire test-named-wire
```
