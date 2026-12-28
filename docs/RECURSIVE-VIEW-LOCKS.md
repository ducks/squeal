# Locking views with cycles and invoker permissions

Slice 256 permits a view to depend on another view that leads back to it.
Stored definitions bind against source descriptors. Query execution still
checks the expansion graph and reports 42P17 for a cycle. Catalog validation
checks normal expansion and uses descriptor binding when a recursive rule
prevents expansion. DROP VIEW CASCADE traverses regular view dependencies
and removes affected definitions, ACLs and comments together.

LOCK traverses view dependencies under the owner by default. WITH
(security_invoker) uses the requesting role for the next dependency.
Permissions on an inherited parent cover locking its descendants.

This change covers regular views and explicit locks. General SELECT by other
roles, cascading to materialized views and other kinds of dependencies are
outside the supported scope.

## Reproduction

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/recursive_view_locks.py
RUST_MIN_STACK=8388608 make lint test
```

The paired test checks 49 observations across restart. The unchanged
test_setup and lock probe agrees on all explicit locks and cascading DROP
output. The remaining differences are named schema paths, ALTER ROLE SET
and the atomic operations export.
