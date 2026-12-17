# Relation lookup context

Relation reads and portal snapshot construction now use the explicit lookup
context introduced for regclass. An internal Empty context hides unqualified
public tables and sequences, while explicit public names and implicit pg_catalog
reads remain usable. Quoted identifier text remains separate from qualification.

Creation has a separate boundary: unqualified CREATE TABLE, CREATE SEQUENCE and
CREATE TYPE fail with 3F000 when there is no creation namespace. Existing-object
write targets fail with 42P01 when hidden by the path. ALTER DEFAULT, DROP and
sequence ownership honor the context before mutation. Unsupported catalog writes
retain their existing rejection.

INSERT and COPY resolve their target during preparation and retain its explicit
public qualification. Executing a bound write after a path change therefore keeps
its original target. SELECT snapshots use the binding context; execution can use
a different evaluation context without changing their resolved table contents.
This does not yet implement prepared statement reanalysis at a later Bind.

The engine tests exercise real catalogs and plans: failure atomicity across reads
and DDL/DML, distinct missing-creation-schema errors, qualified joins and dotted
names, implicit catalog reads, ownership cleanup, snapshot lookup and pinned
INSERT/COPY targets. Existing default-path SQL and client regressions remain
separate qualification from these internal context tests.

SQL empty search_path remains rejected. Enum type parsing, sequence expressions
and prepared reanalysis must be finished before enabling it. The read-only
Discourse demo and full dump restore remain unqualified; this slice does not
advance the last dump blocker at line 16.
