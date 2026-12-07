# Sequence definitions and value-state prerequisites

Slice 011b18 implements sequence definitions as distinct persisted relations.
CREATE SEQUENCE supports smallint, integer and bigint definitions, signed
INCREMENT, MINVALUE/MAXVALUE (including NO MINVALUE/MAXVALUE), START, CYCLE/NO
CYCLE and CACHE 1. Type limits, direction-dependent defaults and validation order
follow PostgreSQL 18.7. Positive cache sizes above one remain unsupported.

Tables and sequences share a namespace and the existing 128-relation capacity.
DROP rejects the wrong relation kind. Creation and deletion use normal catalog
transactions, WAL and checkpoints, including rollback and failed transactions.
Recovery validates normalized definitions and namespace collisions. Older catalogs
without sequence metadata remain readable. Tests inspect persisted definition
fields independently, rather than treating CREATE command tags as proof of state.

The original definition slice does **not** allocate sequence values. It does not provide nextval,
setval, currval, lastval, regclass resolution, SELECT from sequences, pg_sequence
introspection, ownership/dependencies, ALTER SEQUENCE, restart, temporary/unlogged
sequences, caching beyond one, or IF EXISTS/IF NOT EXISTS. Those operations fail
explicitly. START and CYCLE are stored definition properties, not claims that
value allocation or cycling already works.

## Why values need a separate path

Follow-up slice [011b19](SEQUENCE-VALUES.md) implements bounded direct value
calls, stable identities, migration and committed-only durable state updates.
The prerequisites below record the original design boundary. General volatile
expressions, sequence defaults and independent concurrent allocation remain open.

Current transactions hold the database mutex and clone Catalog into a working
copy. Commit publishes that copy; rollback discards it. Store commits are
checksummed full-catalog records. Putting mutable sequence values in that working
copy would roll allocations back and could publish uncommitted table changes if
the implementation tried to persist the whole transaction early.

Pinned PostgreSQL reference probes establish these boundaries:

- nextval and setval on an existing sequence survive rollback.
- setval(seq, 42, false) leaves the next returned value at 42, not 43.
- Creating a sequence, allocating a value, then rolling back removes that object.
- Dropping and recreating a sequence creates different state. Rolling back restores
  the original sequence, including its previous allocation state.

These are reference findings, not Squeal compatibility passes.

Before implementing value functions, the next slice needs:

1. Durable object identity/generation, separate from reusable relation names.
   Definition metadata currently has no relation OID. A migration must assign
   stable identities before handles or sequence state can refer to them.
2. Non-rollback allocation state with checked bounds and increment arithmetic,
   distinct from transactional creation/deletion and session currval/lastval.
3. A durable state-update path that never serializes uncommitted table changes.
   State replay must compose with catalog commit, rollback, checkpoints and
   drop/recreate. Sequence updates must not be overwritten by a stale working copy.
4. Deliberate locking and expression execution. A separate state mutex alone
   would not fix the current database-wide transaction lock: planning still
   acquires it. Qualify multi-session allocation and lock ordering before claiming
   PostgreSQL-like concurrency.
5. Real regclass resolution and effectful expression evaluation, including defaults,
   prepared parameters, error paths and aborted statements. Never allocate during
   Parse/Describe or evaluate nextval as an ordinary cached literal.
6. Crash and storage-failure tests that define acknowledgement guarantees. Start
   with CACHE 1; reserve larger blocks only after correctness is established.

The value journal/record format and lock changes are not implemented by this slice.
Existing table commit failure handling and fail-closed recovery remain intact.

## Qualification

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --sequences-only'
nix-shell --run 'make test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
```

See [the milestone evidence](../evidence/milestones/011b18-sequence-definitions.json).
Discourse import/replay/boot remains unqualified. Whole-file upstream score stays
2/235; the full upstream schedule is not rerun for this definition slice.

Post-creation ownership is now qualified in [slice 011b22](SEQUENCE-OWNERSHIP.md).
The earlier scope statements above record the original implementation boundary.
