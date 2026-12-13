# Wide tables

Slice 011b31 raises the table width limit from 64 to 128 columns. The captured
Discourse `user_options` declaration has 85 columns; its unchanged CREATE and COPY
block now import all three retained rows. Every field matches PostgreSQL 18.7,
including after restarting Squeal. This qualifies one table, not a full restore
or application boot.

## Bounds and accounting

CREATE and catalog recovery share the same width limit. A 129-column CREATE
fails with SQLSTATE 54000 without publishing the table. Column headers, names
and qualifiers now count toward catalog write/recovery budgets as well as portal
snapshots. Defaults and row values remain separately charged. Empty tables cannot
bypass the metadata budget. This tighter accounting can reject an older catalog
that was already near the stored-value budget.

The 32 MiB catalog budget, 10,000-row bound, 128-relation bound, 128-parameter
bound and 128-column combined source/join bound remain. Two individually valid
85-column tables therefore cannot be joined yet. These are explicit execution
limits, not an RSS guarantee or PostgreSQL's maximum table width.

## Qualification

Generic 65-, 85- and 128-column tables exercise defaults and complete result rows.
The wire comparison uses 128 parameters, last-column NOT NULL/CHECK failures,
prepared statement reuse after failure, reversed column ordering, COPY, and text
and binary result metadata/data. Expression projections avoid the existing gap
in direct-column origin metadata; no metadata fields are stripped to claim parity.

Both WAL layouts, at checkpoint thresholds 1 and 1000, retain all 128 fields,
defaults and constraints after a process crash while discarding uncommitted rows.
Valid-checksum corruption tests reject oversized stored schemas, shortened rows
and a wrong type in the last field. Unit tests cover atomic capacity rejection,
serialization, exact snapshot budgets and catalog metadata/value budgets.

The original CREATE audit improves from 378 to 379 of 401 independently accepted
declarations. Remaining failures are numeric modifiers (6), qualified extension
types (5), tsvector (6), UUID (4) and int4range (1). The blocked search tables still
contain 16 post, 12 topic and 3 user rows. Full catalog capacity, separate DDL,
remaining data and actual Discourse replay still need qualification. The upstream
whole-file score remains 2/235; that schedule was not rerun for this slice.

See [milestone evidence](../evidence/milestones/011b31-wide-tables.json) for commands,
counts and artifact hashes. Raw local evidence is in
`evidence/runs/20261213-wide-tables`. PostgreSQL source guidance is the pinned
18.7 tuple construction/printing, executor constraints and COPY attribute mapping.
