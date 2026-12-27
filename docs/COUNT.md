# Counting visible posts

COUNT(*) counts each row that passes WHERE. COUNT(expression) evaluates
its argument per row and skips NULLs. Both return bigint and produce zero
on empty ungrouped input. Grouping, ordering, joins and pagination share
the [integer SUM](SUM.md) pipeline and its 128 aggregate slot limit.
Calls must be direct projections or ordering expressions. Aggregate
DISTINCT, FILTER, windows and stored aggregate views remain unsupported.

Run with Rust 1.86 and PostgreSQL 18.7 in the project Nix shell.

```sh
make lint test
make test-tag-counts test-tag-visibility
make test-sql
```

The [aggregate probe](../tests/sum.py) matched 48 observations, including
prepared binary results, empty inputs, left joins, mixed aggregates and
the application's post count with deleted, out-of-range and hidden rows.

Using the [development setup](TAG-VISIBILITY.md), the latest list still
returned HTTP 200. A Rack GET of /t/5.json passed the post count and
then failed at MAX(posts.post_number) with SQLSTATE 42883.
The following [integer MAX slice](INTEGER-MAX.md) fixed this query.
