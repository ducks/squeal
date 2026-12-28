# Unqualified EXISTS probes

During SELECT preparation, equality predicates under AND can reference a
visible outer column by its bare name. The inner query may have no source
or a list of ordinary tables, catalogs or stored views. A matching inner
name takes precedence, even when multiple inner columns make it ambiguous.
The outer binder also reports ambiguous probes.

This extends the existing qualified EXISTS implementation. Both kinds of
probe share the same limit of 32 keys, execution-local membership set,
NULL behavior and restrictions on grouping and pagination. The extra scope
lookup does not cover derived inputs, table functions, explicit inner joins
or general predicates inside OR.

The differential checks in tests/in_subqueries.py cover mixed keys, aliases,
local shadowing, ambiguity, a stored view, prepared execution and the final
anti-join between pg_enum and pg_type from PostgreSQL 18.7 enum.sql.
