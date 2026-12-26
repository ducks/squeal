# Btree key order, in progress

The previous replay stopped at line 32219 on a partial index over
`created_at DESC, id DESC`. PostgreSQL 18.7 indexcmds.c sets NULLs first
by default for descending keys and last for ascending keys. Explicit
NULLS FIRST and NULLS LAST override the default independently for each key.

## Behavior

Ordinary btree indexes support per-column ASC, DESC, NULLS FIRST and
NULLS LAST, including partial indexes. Equal keys use ascending row position
as the final tie breaker. These settings do not change SELECT planning or
the separate ORDER BY grammar. Explicit ordering on GIN or unique indexes
is rejected. INCLUDE columns remain separate work.

Default-order indexes omit the order field, as before. Fixed-size column,
predicate and order data use boxed slices or strings so the in-memory charge
for a legacy definition stays unchanged. Recovery checks the option count,
then verifies row membership and order using the same comparison as writes.

The storage test builds 16 two-column partial indexes through prepared DDL,
adds rows by INSERT and fragmented COPY, and reads the native checkpoint.
For each index it compares the retained positions with PostgreSQL 18.7
ORDER BY results, using insertion position to break ties. The comparison
includes duplicate keys, NULL keys and excluded rows.
