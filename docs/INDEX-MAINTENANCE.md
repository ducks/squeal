# Maintenance of routine expression indexes

A B-tree key can call a schema-qualified immutable PL/pgSQL routine with
one integer column and an integer result. The stored key retains the
routine identity and definition. Validation checks both against the live
catalog, and a dependent index prevents function removal. Nested user
routines and additional expression keys are unsupported.

REINDEX TABLE rebuilds the order, and ANALYZE records the expression's
row count and null count. VACUUM FULL rewrites rows in physical order.
CLUSTER USING sorts by an ordinary, nonpartial B-tree key before rewriting
the rows. Both rewrites discard old tuple locations and rebuild indexes.

Run python3 tests/routine_indexes.py and python3 tests/index_maintenance.py
after building squeal. The routine checks compare physical order, search
paths and command notices against PostgreSQL.
