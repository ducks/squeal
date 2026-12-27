# Uncorrelated membership subqueries

Each SELECT binds its own one-column IN and NOT IN inputs. Execution builds a
set on first use and discards it before a prepared statement runs again. A
match wins even when another row is NULL. An empty input gives false for IN
and true for NOT IN, including a NULL left side. Otherwise a NULL on either
side of a missed comparison gives unknown.

The parser allows six nested levels and sixteen subqueries. Each membership
input can return 10,000 rows. Nested sets share a 32 MiB accounting budget for
distinct values. Correlated references, row comparisons and stored subqueries
remain outside this slice. Signed integers compare across widths. Other
supported keys require compatible base types.

Run `make lint test` for the snapshot, depth, lazy evaluation and row limit
checks. Run `cargo build --bin squeal && python3 tests/in_subqueries.py` for
PostgreSQL 18.7 comparisons, including nested UNION and prepared parameters.
