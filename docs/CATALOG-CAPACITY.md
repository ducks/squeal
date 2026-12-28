# Bounded catalog capacity

Slice 011b39 raises the combined table/sequence limit from 128 to 1,024.
The captured Discourse schema contains 401 tables and 367 sequences, so its
768 relations can now coexist. This is a general limit, not a fixture exception.
The same bound applies to CREATE TABLE, CREATE SEQUENCE and recovery validation.

Slice 224 raises the aggregate budget from 64 to 96 MiB so index builds
can coexist with populated heaps in the shared regression database. Individual table payloads and
metadata retain 32 MiB limits. Insert staging and validation charge every
table, including rows shared through a validated snapshot. The former
aggregate limit rejected index creation after a large successful insert.
Column, row, query, frame and connection limits are unchanged. A relation count
limit is not a total process-memory guarantee: snapshots, encoded storage and
connection state have their own bounded allocations.

At capacity, either kind of CREATE fails before publishing a relation or
reserving its identity. Dropping a relation releases a slot; rolling back that
drop restores the occupied slot. Names and OIDs retain their existing semantics.
Recovery rejects an over-limit catalog even if its checksum and identities are
otherwise valid. There is no storage-format change or automatic data migration.

## Qualification

General tests cover mixed tables/sequences at the boundary, unchanged metadata
budgets, atomic rejection, rollback, drop/recreate and identity preservation.
Storage tests exercise both WAL layouts with checkpoint thresholds 1 and 1000,
plus valid-checksum over-limit corruption. Existing SQL, storage, protocol and
ActiveRecord tests provide regression coverage.

The retained-schema probe loads the two original enum declarations, followed by
the original CREATE TABLE and CREATE SEQUENCE statements in dump order inside
one explicit transaction, as in a single-transaction restore. It keeps
them together, checks empty tables and per-server identities, and restarts Squeal.
Native halfvec is preprovided; the reference installs pinned pgvector. Ownership
and default statements are a separate strict continuation, with unsupported DDL
reported instead of ignored.

All 768 relations loaded together, all 733 ownership/default statements matched
PostgreSQL, and restart preserved all relation identities and empty tables.
A representative original table's sequence-backed default and owned-sequence
drop behavior also matched after restart. The declaration batch took about
17 seconds across the reference and Squeal in this local run; this is an
observation, not a controlled performance benchmark.

The initial autocommit declaration probe reached its 180-second runtime limit
while generating about 395 MiB of WAL with a checkpoint threshold of 1,000,000.
Repeated DDL still records catalog metadata and has substantial cumulative cost.
That run earns no combined-load qualification. The transaction-mode probe uses
the ordinary tested checkpoint threshold of 1,000; it does not claim to fix the
autocommit performance issue.

A second autocommit attempt with threshold 1,000 also timed out. Neither
attempt qualifies autocommit loading of the full catalog.

A separate data probe loads the original enum/table/sequence/ownership/default
statements together, then all 401 original COPY blocks in a second transaction.
All 6,302 rows match PostgreSQL as text-wire row multisets, preserving NULLs,
both immediately and after process restart. This checks values and multiplicity,
not cross-server type/origin OID equality. The readback harness has explicit
32 MiB frame, 64 MiB response and 10,010 frame bounds, with per-table deadlines.
Earlier attempts hit the small test client's 256-message and 1 MiB frame limits;
a captured DataRow is about 3.7 MiB. These were harness failures, not SQL failures.
No engine limits were changed to accommodate that reader.

This selected-schema/data probe does not qualify a full dump restore. Extension
statements, functions, views, indexes, added constraints, triggers and sequence
setval statements are explicitly excluded. Full dump restore, restored sequence
positions and application startup remain separate gates.
See [milestone evidence](../evidence/milestones/011b39-catalog-capacity.json)
for commands, hashes, checks and remaining gaps.

Slice 143 validation used `make lint test` and
`cargo build && python3 tests/bitmap_ops.py`. Both storage layouts matched
74 observations each. Tests cover the 32 MiB per-table limit, aggregate
overflow across three relations, late inserts after preparation and recovery.

For slice 224, `nix-shell --run 'make lint test'` verified validation of
shared bytea and text payloads and rejection of a prepared insert after
three 31 MiB inserts. The rejected target stays empty.
`nix-shell --run 'cargo build --bin squeal && python3 tests/bitmap_ops.py'`
matched 74 PostgreSQL observations in each WAL mode. A larger aggregate
budget can increase memory use. The separate storage limits still apply.
