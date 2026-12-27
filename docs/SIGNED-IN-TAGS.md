# Signed-in topic tags

Discourse combines new and unread topics with UNION ALL. When tagging is
enabled, the report requests the tag IDs for each topic in a JSON array.

```sql
WITH visible AS (SELECT id AS topic_id FROM topics)
SELECT *, (
  SELECT json_agg(json_build_object('id', tags.id))
  FROM topic_tags JOIN tags ON tags.id = topic_tags.tag_id
  WHERE topic_id = visible.topic_id
) tags FROM visible LIMIT 5000;
```

A single direct scan of a nonrecursive CTE uses a derived source. The
outer query must start its projection with an unparenthesized item.
Multiple scans, joins against the CTE and nested references to it remain
unsupported on this path. The existing scalar CTE path is separate.

The scalar projection groups the inner join by its equality key on first
use in each execution. A missing match or NULL key yields SQL NULL. The
outer column must be qualified. Additional predicates, subqueries,
explicit grouping, sorting and pagination inside this correlation are
unsupported. All inner groups are evaluated together, so errors in unused
groups can surface. Input order is unspecified without ORDER BY.

JSON_BUILD_OBJECT accepts text keys and preserves duplicate keys. Values
for both JSON functions can be text, varchar, integers, booleans, JSON
or NULL. JSON_AGG retains NULL elements and yields SQL NULL on empty
input. Each result is capped at 1 MiB. The normal 10,000 row and 32 MiB
grouping and subquery budgets apply.

## Verification

Run in the repository shell with the pinned PostgreSQL 18.7 build.

```sh
cargo build --bin squeal
python3 tests/signed_in_tags.py
python3 tests/correlated_arrays.py
python3 tests/login_queries.py
make lint test
```

The tag suite matched 48 PostgreSQL observations including JSON bytes,
metadata, SQLSTATEs, text and binary results, repeated binds, NULLs and
mixed-width keys. Native checks rejected unsupported correlations, a
second CTE scan and a JSON array larger than 1 MiB. The correlated array
and login suites matched 39 and 86 observations respectively.

To replay the captured Rails SQL from the feature worktree using local
evidence, run the following command. The test copies the store before
starting Squeal.

```sh
python3 tests/signed_in_tags.py --replay ../../squeal/evidence/runs/20261226-boot/store ../../squeal/evidence/runs/rails-probe-OtUsIs/tag-query.sql
```

The unchanged query returned zero rows on the restore. After marking
topic 10 unread for user 2 and adding the garden tag to that topic,
the report returned topic 10 with `[{"id" : 1}]`. This checks the SQL
report independently of browser behavior.
