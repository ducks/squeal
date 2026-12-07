# Durable relation identities

Slice 011b23 establishes relation OIDs for actual user tables and sequences as a
prerequisite for regclass and dynamic schema discovery. It does not yet add the
regclass SQL type, pg_class queries, or a complete Discourse import/boot.

The subsequent [011b24 slice](REGCLASS.md) builds bounded SQL casts, codecs and
sequence/default integration on this registry. Dynamic pg_class and full import
remain open.

The per-database registry maps real public relation names to unique u32 OIDs.
User allocation begins at 16384, separate from the existing internal u64 sequence
identities. Fixed OIDs refer only to the implemented pg_type (1247) and pg_range
(3541) system relations. Names and object kinds come from the catalog's actual
relations; there are no captured application OIDs or name-derived hashes.

## Allocation and transaction contract

Validation precedes creation. Successful allocations reserve a high-water mark
in the committed catalog before a newly created relation can be acknowledged.
The relation itself remains transactional: rollback/disconnect removes provisional
objects, while reservations stay consumed. Commit preserves the latest allocator
high-water mark. Drop removes the live mapping; recreating the same name receives
a new identity. Sequence ownership deletion also removes owned sequence mappings.

The allocator uses a u64 cursor only to represent the terminal 4294967296 sentinel;
all actual OIDs fit in u32. Exhaustion is an explicit error. PostgreSQL instead
uses a cluster-wide allocator that can wrap and checks collisions. This bounded
per-database no-reuse implementation is deliberately stricter, not exact allocator
parity. OID values and consecutiveness must never be compared across engines.

Reservations add storage work to CREATE. They retain the existing serialized
transaction and full-catalog WAL model; no throughput improvement is claimed.

## Storage and snapshots

`relation_format`, `next_relation_oid` and `relation_oids` are stored together.
Older catalogs omitting all fields migrate durably, assigning identities to real
existing objects without altering rows, sequence values or ownership. Partial
metadata is rejected. Validation rejects duplicate/reserved/out-of-range OIDs,
dangling or missing mappings, invalid cursors and unsupported formats.

Read-only snapshots project registry entries for the relations they retain and
account for metadata in their memory budget. They cannot publish schema mutations.
Resolving names and reverse identities must use that snapshot's actual catalog.

Legacy absence detection cannot distinguish a deliberately stripped complete
format group from a genuine older catalog. Format validation checks corruption;
it is not authenticated storage.

## Qualification boundary

Internal catalog/transaction tests verify allocation, kind/name resolution,
nonexecuting preparation, rollback, identity reuse protection and snapshot bounds.
Real-server tests inspect validated persisted records after actual SQL operations,
restart, rollback/crash, owner-table deletion and drop/recreate. WAL and checkpoint
paths cover migration and eleven corruption variants. Exhaustion checks preserve
existing data and continue failing after restart without wrapping.

Existing SQL, protocol, storage and unchanged ActiveRecord checks remain necessary
regressions. The completed milestone report records exact commands and counts.
No additional whole upstream regression pass or application boot follows merely
from adding the registry. The next gate is catalog-aware regclass binding and
text/binary codecs, described in [the regclass plan](REGCLASS-PLAN.md).


Migration enforces the existing memory budget, including added identity metadata;
an older catalog already near that budget can fail migration instead of silently
raising limits. Existing files are not rewritten on a failed validation.

Qualification counts and retained artifacts:
[011b23 evidence](../evidence/milestones/011b23-relation-identities.json).
