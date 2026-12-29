# Stored view subqueries

Slice 255 freezes scalar, IN, derived table and UNION query branches in their
own binding scopes. Each scope expands stars and resolves attribute ordinals
using the local inputs. The containing view records all of their relation
identities. Recovery resolves the complete source graph. Locks and DROP
dependency checks therefore see references inside subqueries.

Projection inlining stops at a view that owns a subquery, grouping or set
operation. This keeps its subquery slots separate from those of the reader
and prevents pushing expressions past a set operation.

The supported subset requires independent branches. LATERAL, correlated
references, EXISTS, ARRAY queries and table functions remain unsupported in
view definitions.

## Reproduction

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/view_subqueries.py
python3 tests/in_subqueries.py
python3 tests/derived_tables.py
RUST_MIN_STACK=8388608 make lint test
```

The larger debug stack is for an unrelated parser nesting test. The lock.sql
probe now agrees on the subqueries and derived view sections. Named schemas,
recursive views and the atomic regression export are tracked separately.
