# Relation identity audit

PostgreSQL 18.7 reference audit for the registry prerequisite to regclass. A
registry alone does not implement regclass, pg_class, SQL introspection or Discourse
boot. It gives actual stored tables/sequences identities that those later APIs can
use without inventing captured OIDs.

## Reference behavior and source

- `src/include/access/transam.h` defines `FirstNormalObjectId` as 16384.
- `src/include/catalog/pg_type.h` declares pg_type's relation OID as 1247;
  `src/include/catalog/pg_range.h` declares pg_range's relation OID as 3541.
  These are relation OIDs, not those catalogs' row-type OIDs or the OIDs of types
  described by their rows.
- `src/backend/access/transam/varsup.c`, `GetNewObjectId`, allocates from a
  cluster-wide unsigned 32-bit counter under `OidGenLock`. It WAL-logs batches of
  future IDs with `XLogPutNextOid`, increments the counter, and skips the reserved
  range on startup/wraparound. Allocation is not undone by transaction rollback.
- `src/backend/catalog/catalog.c`, `GetNewOidWithIndex`, checks candidates against
  the target system catalog using `SnapshotAny`, which includes uncommitted and
  recently dead rows. PostgreSQL can wrap and eventually reuse unoccupied OIDs;
  it does not promise permanent never-reuse.
- `src/backend/catalog/heap.c` allocates the new relation identity during relation
  creation. Type/array/index/TOAST objects may also allocate IDs, so ordinary table
  OIDs are neither a dense counter nor predictable from CREATE counts. Failure
  timing affects which allocations have already happened.

A rolled-back relation disappears while its allocated identity is not immediately
reissued. Dropping and recreating a name produces a new identity. Rolling back
DROP-and-recreate restores the old object's identity; it does not mutate that
object into the replacement. Exact user OID numbers must not be compared between
independent database engines or runs.

## Squeal's explicit contract

The proposed registry uses an independent, per-database `name -> u32` map for
supported user tables and sequences. It starts normal IDs at 16384 and keeps a
u64 next-ID field so `u32::MAX + 1` is an unambiguous exhaustion sentinel. At
exhaustion, reject new allocations before changing the catalog. Do not wrap or
reuse IDs. This is intentionally stricter and simpler than PostgreSQL's wrap and
collision-search behavior, not an identical allocator implementation.

Keep relation OIDs separate from Squeal's existing u64 sequence identities. A
sequence owns both identities for different purposes; sequence values, session
currval/lastval caches and default dependencies continue to use the existing
identity until an explicit later design changes them. Never cast that internal
identity down to u32 or use captured PostgreSQL OIDs as fixture constants.

The registry accounts for the actual supported immutable system relations using
their fixed PostgreSQL relation OIDs. Do not advertise unsupported catalogs merely
to fill the system range. Public/catalog namespace resolution must continue to
follow the real supported relation lookup rules.

## Reservation and transaction invariants

1. Validate a CREATE and stage the complete relation before publishing schema.
2. Persist any consumed identity high-water mark in committed allocator metadata
   before making the newly assigned relation usable or acknowledging success.
3. Keep relation existence transactional. Reservation publication must not publish
   another statement's uncommitted tables, defaults, ownership or rows.
4. Rollback and disconnected transactions discard provisional relations but do
   not rewind committed reservations. Commit merges the allocator's maximum
   high-water mark so an older transaction snapshot cannot lower it.
5. Failed CREATE that never assigned an identity may consume none. Do not claim
   PostgreSQL-identical allocation timing or gap counts. Any identity already
   assigned to a relation and exposed must never be reassigned after failure.
6. A storage failure after reservation leaves the database unavailable under the
   existing uncertain-commit policy. Restart may observe a skipped reservation;
   it must not silently reuse an acknowledged identity.
7. Removing a relation removes its registry entry. Cascade from owner-table DROP
   must also remove all deleted owned-sequence entries atomically. Rollback
   restores the old entries; recreating the names gets fresh ones.

## Recovery, migration and snapshots

Stored current-format registries need exact coverage of all user tables/sequences,
unique normal-range OIDs, and a next-ID value greater than every allocated live
OID and no greater than the exhaustion sentinel. Reject missing entries, dangling
names, duplicate OIDs, reserved/zero values, invalid format versions and incomplete
metadata. Root catalog validation must still reject same-name table/sequence
collisions. A valid registry does not excuse broken sequence state or ownership.

Treat absent format/registry/counter together as the legacy state. Partial absence
must not silently reset the allocator. Migration assigns deterministic IDs to real
legacy objects, leaves internal sequence identities and defaults unchanged, and
publishes the migrated catalog durably before serving sessions. Reopening should
not rerun allocation. Legacy stores have no previous public relation-OID contract,
so the first assignment is new state rather than preservation of nonexistent IDs.

SELECT snapshots should retain each included relation's existing ID, never allocate
fresh IDs. Project only supported relations actually retained by the snapshot and
any real sequence definitions copied for defaults; preserve the allocator bound
needed to validate those entries. Account map keys and node/value overhead before
cloning. Such snapshots are read-only and must never be published as live catalogs.

## Validation required for the slice

- Multiple CREATEs, mixed tables/sequences, dropping and recreating names.
- Aborted CREATE, DROP-and-recreate rollback, and failed CREATE without partial state.
- Exhaustion at the final valid OID and the sentinel, including multiple CREATEs
  within one transaction.
- Owned-sequence automatic deletion and dependency-blocked owner-table deletion.
- Prepared utilities do not allocate on Parse/Bind/Describe.
- Committed and reserved identities after WAL/checkpoint recovery, including
  crash with provisional relations and uncertainty boundaries.
- Legacy migration, reopen stability and corrupt registry rejection.
- Snapshot ID preservation and bounded accounting for retained relations.

Raw functional PostgreSQL probes are under
`evidence/runs/20261207-relation-identities/`. Those disposable reference probes
use sync-disabled startup to avoid unrelated local fsync stalls. They establish
SQL/identity behavior only; Squeal durability must be qualified separately with
normal synced storage and its actual crash tests.
