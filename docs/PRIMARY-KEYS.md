# Primary keys, in progress

Slice 011b85 follows the completed native-view integration. The unchanged dump
currently stops at `ALTER TABLE ONLY public.access_control_lists ADD CONSTRAINT
access_control_lists_pkey PRIMARY KEY (id)` on line 28985. It contains 379 named
primary-key additions, all single-column, but the native representation must
support general bounded column lists rather than fixture names or shapes.

The PostgreSQL contract covers atomic validation of existing rows, uniqueness,
implicit NOT NULL, one primary key per table, composite-key equality, constraint
and supporting-index identities, rollback and drop lifecycle. Write enforcement
must apply to INSERT and COPY, including duplicates within one command. Recovery
must validate both metadata and stored rows before serving clients.

Initial reference probes establish 23505 for duplicate keys, 23502 for NULL keys,
and 42P16 for a second primary key. Failed additions leave the table unchanged;
rollback restores a dropped constraint and removes writes made without it.
These are PostgreSQL-only results, not native compatibility credit.

A native validation kernel now retains bounded composite keys using
the existing typed Value ordering. It rejects NULLs and duplicates and checks
payload limits before cloning keys. Kernel tests cover scale-equivalent numeric
values, NaN payloads, signed zero, duplicate column indices and unchanged state
after rejected input. Optional key metadata is now stored on tables and included
in snapshot/catalog memory accounting. Prepared writes detect key-definition
changes and validate existing plus staged keys before publication. COPY uses that
same write path. Catalog validation checks key names, columns, NOT NULL metadata
and stored-row uniqueness independently of cached ordinary row validation.

Kernel qualification includes serialized reload, rejected duplicate writes,
multirow INSERT/COPY atomicity, and metadata-only WAL deltas. These additions are
qualified by kernel tests. Named/generated ALTER TABLE ADD PRIMARY KEY and
primary-key DROP CONSTRAINT now execute through simple and prepared paths.
Supporting index names have real relation OIDs, snapshot retention and drop cleanup.
The live suite passes 42 row/SQLSTATE comparisons plus prepared lifecycle checks.
Both WAL layouts pass process-restart checks with checkpoint intervals 1/1000.
Twelve malformed-definition/duplicate-row cases with valid checksums are rejected
across append WAL and checkpoints. Publication fault injection and broader SQL
qualification remain pending.

The first strict dump replay timed out at 600 seconds before COPY or primary-key
DDL, with no SQL error. It does not prove restore advancement. A new run with an
1800-second diagnostic limit is active in `/tmp/squeal-primary-strict-1800.log`;
its artifacts are under `evidence/runs/20261223-primary-keys/strict-1800`.

General indexes, foreign keys, deferred
constraints and planner index scans are not implied by this slice. Unsupported
forms must fail explicitly. Native supporting identity and enforcement cannot be
replaced by accepting DDL as a no-op.
