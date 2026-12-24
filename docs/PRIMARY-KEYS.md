# Durable primary keys

Slice 011b85 follows the completed native-view integration. At the start of this
slice the unchanged dump stopped at `ALTER TABLE ONLY public.access_control_lists
ADD CONSTRAINT access_control_lists_pkey PRIMARY KEY (id)` on line 28985. It contains 379 named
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
in snapshot/catalog memory accounting. Prepared writes use the current key
definition and NOT NULL columns at execution and validate existing plus staged
keys before publication. COPY uses that
same write path. Catalog validation checks key names, columns, NOT NULL metadata
and stored-row uniqueness independently of cached ordinary row validation.

Kernel qualification includes serialized reload, rejected duplicate writes,
multirow INSERT/COPY atomicity, and metadata-only WAL deltas. These additions are
qualified by kernel tests. Named/generated ALTER TABLE ADD PRIMARY KEY and
primary-key DROP CONSTRAINT now execute through simple and prepared paths.
Supporting index names have real relation OIDs, snapshot retention and drop cleanup.
The live suite passes 103 row/SQLSTATE comparisons plus prepared lifecycle checks.
It covers CHECK/NOT NULL constraint-name collisions, repeated/missing key columns,
and dependent views referencing the supporting index through regclass. Both
DROP CONSTRAINT and DROP TABLE reject those dependencies before mutation.
Those checks include INSERT prepared before ADD PRIMARY KEY, reused to reject a
duplicate, and reused after DROP CONSTRAINT to accept it. Column/default/CHECK
schema changes retain their existing invalidation rules; replacement tables
retain the existing NOT NULL schema checks. Recovery additionally rejects a
stored JSON key definition even on an empty table.
Both WAL layouts pass process-restart checks with checkpoint intervals 1/1000.
Twelve malformed-definition/duplicate-row cases with valid checksums are rejected
across append WAL and checkpoints. The full `make test-sql` suite passes 2074
differential statements plus its protocol, formatter and script comparisons.

Publication fault injection now passes 50 ADD/DROP subscenarios across both WAL
layouts, covering write/sync/checkpoint/publication boundaries and injected
short writes, disk-full and sync errors. The tests fault COMMIT after identity
reservation, require no premature success, check atomic key/row recovery,
exercise recovered uniqueness enforcement and verify identity allocation and a
second restart. Command inside Nix: `cargo build --bin squeal --features
fault-injection --target-dir target/faults && python3 tests/storage.py
StorageTest.test_primary_key_publication_faults && python3
tests/preallocated_storage.py PreallocatedTest.test_primary_key_publication_faults`.

COPY comparisons cover fragmented input, exact successful protocol frames,
existing-row and same-batch duplicates, NULL keys, atomic publication, failed
explicit transactions and rollback. Typed live probes cover numeric rounding,
NaN, signed zero, JSONB numeric equality, array bounds, inet canonical forms,
timestamptz offsets and bytea. The 1,024 table/sequence/view capacity excludes
supporting indexes: each table permits at most one primary key, so identities
remain bounded by 2,048 entries, and their metadata is charged to the catalog
byte budget. A capacity test adds a key at the base-relation limit, reloads it
and verifies enforcement while excess base relations still fail atomically.

The bounded slice is complete. These checks do not establish general index
support. Existing startup migration
populates legacy NOT NULL names before accepting commands.

The final audit fixed error precedence: ADD PRIMARY KEY on a JSON column now
returns PostgreSQL 42704 before scanning duplicate or NULL rows. Both unit and
live regression cases pass, with unchanged catalog state after rejection.
Reference evidence:
`evidence/runs/20261224-index-contract/reference.json`; native reproduction:
`/tmp/squeal-primary-json-precedence-before.log`; passing checks:
`/tmp/squeal-primary-json-order-units.log` and `/tmp/squeal-primary-json-order-live.log`.

Final integration command `make test-storage test-sql` passed on the audited
implementation: 153 storage tests across 21 suites and 2074 differential SQL
statements plus protocol/formatter/script comparisons. Log:
`/tmp/squeal-primary-final-integration.log`. The final unchanged dump replay at
source checkpoint c347712 completed under
`evidence/runs/20261224-primary-keys/strict-final`, reaching the unique-index
statement at line 32016 without timeout. Its binary SHA-256 is
`f238c1ba0c07073e39ad980b00125a863cd6d2fb3c483849e1920f41b52400c6`.
The subsequent JSON-only error-precedence fix passed lint, 365 Rust tests,
22 Python tests and all 103 live comparisons; it was not credited with a new
full dump replay or full storage/SQL rerun.

Acceptance evidence by contract:

1. Named/generated single and composite keys: `tests/primary_keys.py`, including
   supporting relation-name collisions and generated suffix selection.
2. Atomic ADD validation, uniqueness, NOT NULL and malformed column lists:
   live SQL comparisons plus `engine/primary_key.rs` kernel tests.
3. INSERT/COPY atomicity and failed transactions: fragmented live COPY probes,
   retained prepared INSERT probes, kernel batch checks and restart tests.
4. Naming and lifecycle: live CHECK/NOT NULL collision tests, regclass identity,
   dependent-view DROP rejection, rollback, name reuse and OID recovery tests.
5. Recovery: both WAL layouts at checkpoint intervals 1/1000; 12 malformed
   recovery cases; 50 ADD/DROP publication fault subscenarios; full storage suite.
6. Typed equality and application progress: 103 SQL comparisons, prepared/COPY
   conversations and unchanged restore to the unique-index statement. The
   replay and subsequent focused fix have separately identified evidence above.

The first strict dump replay timed out at 600 seconds before COPY or primary-key
DDL, with no SQL error. The subsequent 1800-second run completed without a
timeout and advanced through the primary-key section. Its next blocker is
`CREATE UNIQUE INDEX associated_accounts_provider_uid` at line 32016, SQLSTATE
42601. It created 401 tables, 367 sequences, eight functions and one view,
completed 401 COPY commands and 745 ALTER TABLE commands. Full restore remains
unqualified. Raw report: `evidence/runs/20261223-primary-keys/strict-1800/report.json`.

Command: `python3 tests/strict_restore.py --dump
evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output
evidence/runs/20261223-primary-keys/strict-1800 --timeout 1800` inside Nix.
The dump SHA-256 is `caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688`;
the tested binary SHA-256 is `1ecb699f1a4849c413174ed22086c9e4d0bc67a1172bb3392fe03b0c424bf414`.

General indexes, foreign keys, deferred
constraints and planner index scans are not implied by this slice. Unsupported
forms must fail explicitly. Native supporting identity and enforcement cannot be
replaced by accepting DDL as a no-op.
