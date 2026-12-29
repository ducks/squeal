# Bind constant VALUES expressions and reuse catalog snapshots in WITH scans

Computed VALUES rows and multiple aliases of a catalog scan need correct expression types and visibility.
Infer nonvolatile expression types against an empty input. Validate literal integer arithmetic during planning. Reuse one catalog snapshot for every direct alias of an unmodified catalog projection.
Mixed concrete types, volatile expressions and repeated arbitrary WITH subqueries remain unsupported.

Run `cargo build --bin squeal && python3 tests/constant_values.py` against PostgreSQL 18.7.
Compare 12 observations including a large text sort, grouped filter, division error and catalog self-join on PostgreSQL.
