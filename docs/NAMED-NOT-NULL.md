# Named NOT NULL constraints

Slice 011b25 adds inline `CONSTRAINT name NOT NULL` declarations to CREATE TABLE.
The retained plugin-bearing Discourse dump contains 42 such declarations across
21 tables. Names are stored schema metadata, not discarded syntax.

Each required column has one constraint name. Repeated matching declarations
coalesce; named and unnamed declarations on the same column retain the explicit
name. Different explicit names on one column conflict. Explicit names can repeat
across tables, but cannot identify different constraints within one table.

Unnamed declarations receive generated names in column order. Generation avoids
existing names across the supported public namespace and names already chosen
in the statement. It follows PostgreSQL's table/column byte budgeting and numeric
suffixes. A later explicit name does not retroactively change an earlier generated
name; a collision fails atomically.

Explicit constraint names are bounded to 63 UTF-8 bytes. Longer names fail with
`0A000`; PostgreSQL clips them and emits a notice, which is not implemented here.
Generated names use complete UTF-8 characters within the byte budget.
Unquoted constraint names follow PostgreSQL's ColId keyword categories; quoted
reserved words remain valid identifiers.

INSERT, prepared writes and COPY use the existing NOT NULL enforcement. A failed
multirow statement publishes no rows. Constraint names do not appear in
PostgreSQL's NOT NULL violation message: the diagnostic identifies the column and
table. SQLSTATE/primary-message comparisons remain separate from exact protocol
claims because Squeal does not yet provide all PostgreSQL diagnostic fields.

## Storage and scope

Current tables store a versioned name map whose keys exactly match the required
column set. Recovery validates name uniqueness, valid indexes, identifier bounds
and memory accounting. Snapshot and prepared schema metadata retain the names.
Partial or corrupt current metadata fails rather than regenerating names.

Legacy tables with both naming fields absent migrate deterministically and
publish the upgraded catalog durably before serving requests. These names are a
Squeal migration policy; old metadata cannot recover PostgreSQL's historical
creation order or names that were never stored.

Only inline NOT NULL is added here. Named NULL/defaults, other constraint kinds,
table constraints, NO INHERIT/NOT VALID/deferrability options, rename/drop constraint
and pg_constraint discovery remain outside this slice. Unsupported forms must fail
explicitly. Full Discourse import, query replay and boot remain unqualified.

The reference audit uses pinned PostgreSQL 18.7 source and a disposable server.
Qualification passed 1,662 SQL comparisons, 167 engine plus 7 runner Rust tests,
15 Python tests, 69 storage tests and the existing wire/transaction/ActiveRecord
suites. The focused tests include 26 SQL statements, 52 exact conversations,
13 SQLSTATE/primary-message checks and 4 separately labeled SQLSTATE-only checks.

Commands, retained hashes and scope limits are in the
[milestone report](../evidence/milestones/011b25-named-not-null.json). The full
unchanged upstream schedule was not rerun; coverage remains 2/235.
