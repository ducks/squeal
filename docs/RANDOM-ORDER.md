# Suggested topic ordering

Zero-argument random() returns a volatile double precision sample in
[0, 1). Each evaluation uses 52 bits from getrandom. ORDER BY can use the
projected value or a separate sort key. Seeded streams, range arguments
and exact PostgreSQL random sequences remain unsupported.

Run with Rust 1.86 and PostgreSQL 18.7 in the project Nix shell.

```sh
make lint test test-topic-queries
make test-tag-counts test-tag-visibility
```

The random test compares field metadata and row counts across six queries.
It checks range, variation, ordering, visibility and limits independently
on each server. The two-call volatility check runs without sorting because
PostgreSQL can reuse a projected random value when it is also the sort key.
The probe does not establish parity for duplicate volatile projections
under ORDER BY.

On the [development forum](TAG-VISIBILITY.md), GET /latest.json returned
200 with IDs 5, 10 and 8. GET /t/5.json passed the post age and suggested
topic queries, then returned 500. Capturing the failed PG connection call
showed the unsupported statement below.

```sql
WITH RECURSIVE subcategories AS (
    SELECT 4 id, 1 depth
    UNION
    SELECT categories.id, (subcategories.depth + 1) depth
    FROM categories
    JOIN subcategories ON subcategories.id = categories.parent_category_id
    WHERE subcategories.depth < 2
)
SELECT id FROM subcategories
```

The following slice added [recursive category traversal](RECURSIVE-CTE.md) for this query.
