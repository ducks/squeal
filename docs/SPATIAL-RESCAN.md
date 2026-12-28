# Dependent spatial probes

An EXISTS predicate without extracted equality keys can supply the outer
row to a filtered table scan. The executor builds the box from the current
parameters and starts a new search, stopping at the first match. A statement
permits up to 10,000 dependent calls. VALUES accepts point constructors with
two literal arguments.

Unordered UNION ALL can stream up to the table row bound within the byte
budget. INSERT accepts this larger stream for full-width, naturally ordered,
type-identical integer, boolean and text targets without conflict clauses.
Result and sort limits still apply to materialized queries.

Run `cargo build --bin squeal && python3 tests/spatial_rescan.py` to compare
the 10,203-row write and dependent scans with PostgreSQL 18.7 across restart.
