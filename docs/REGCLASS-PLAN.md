# Relation identities and regclass: next import gates

Source audit after slice 011b21, not implemented behavior or a compatibility pass.
The pinned reference is PostgreSQL 18.7, notably
`src/backend/utils/adt/regproc.c` (`regclassin`, `regclassout`, `to_regclass`),
`src/backend/commands/sequence.c`, and the dependency/catalog machinery.

## Why this is more than accepting a cast

The dump's `nextval('public.some_ids'::regclass)` binds a relation identity, not a
string to be resolved afresh for every insert. PostgreSQL regclass also represents
tables and other pg_class objects, not just sequences. Output can be a visible
quoted name, a qualified name, `-` for zero, or a numeric OID for an absent object.
Numeric input need not identify an existing object. Named input resolves an actual
relation or fails. A subsequent sequence operation checks its target kind.

Squeal currently has stable internal u64 sequence IDs and table names as keys.
Those IDs are not PostgreSQL OIDs and must not simply be exposed as regclass.
Its generic value output/conversion paths mostly lack access to a live catalog;
regclass name resolution/output therefore needs an explicit catalog context.
Immutable pg_type/pg_range tables describe supported behavior, but there is no
complete dynamic pg_class relation catalog. Adding a fabricated pg_class would
hide missing identity semantics rather than supply them.

## Ordered implementation

1. **Lifecycle ownership (011b22).** Keep OWNED BY distinct from a default's
   reference to a sequence. This can use existing sequence identities and immutable
   table/column references because rename/drop-column/inheritance are unsupported.
   Owner-table deletion must remove owned sequences atomically, reject dependencies
   from surviving objects, and support rollback/recovery. No new OID claims.
2. **Durable relation identity registry.** Allocate bounded u32 relation OIDs for
   actual user tables/sequences, keep names and kinds resolvable in both directions,
   and account for supported system relations. Do not use names/hash-derived IDs or
   captured reference OIDs. Define allocation, abort/drop/recreate, exhaustion,
   per-database namespace and migration contracts before introducing the type.
   If non-reuse is chosen, persist reservations across aborted creates just as
   internal sequence IDs already do. Validate uniqueness and dangling identities
   on recovery; snapshots retain needed identity metadata within memory budgets.
3. **Catalog-aware regclass type.** Add OID 2205, length-four text/binary codecs,
   NULL/zero/numeric behavior, identifier parsing/quoting and supported namespace
   resolution. Pass an explicit catalog context to binding/input/output where
   required. Add actual type/input metadata, comparison/cast rules, storage and
   prepared-result descriptions. Audit input volatility rather than folding
   runtime casts into stale literal names. Do not claim arbitrary search_path
   behavior until supported.
4. **Sequence/default integration.** Resolve typed regclass to the real sequence
   identity and kind; retain default dependencies and safe prepared invalidation.
   Test create/drop/recreate, rollback, stored regclass values whose target was
   dropped, explicit regclass parameters and name/numeric input errors separately.
   PostgreSQL may replan prepared queries; Squeal's current explicit rejection of
   stale plans must remain documented until equivalent replanning exists.
5. **Original dump forms and application introspection.** Replay the original
   default declarations and metadata queries without stripping casts. Derive any
   dynamic catalog rows from the registry and real stored schema. Keep full import,
   reference replay and actual Discourse boot as distinct gates.

## Tests and parallel work

Reference behavior probes and byte-codec/error audits can proceed independently.
Storage identity allocation/migration and catalog-aware binding must share one
coherent design before they are split into code tasks. Add a dedicated qualified
slice for each stage. Existing whole PostgreSQL tests and original captured
queries remain the evidence; do not replace them with a sequence-only spelling
of regclass or infer a running application from adapter probes.

## Retained dump measurement

The unchanged `evidence/runs/20261203-discourse-restore/restored.sql` contains 367
ALTER SEQUENCE OWNED BY declarations and 366 post-creation nextval defaults with
explicit regclass casts. These are counts from the retained plugin-bearing
401-table baseline, not a fresh minimum-core fixture. Both syntax families are
measured import requirements; neither may be stripped and called a faithful
restore. A separately named core-only fixture remains necessary to establish the
smallest default-forum workload.


Slice 011b23 now supplies the bounded durable identity registry, validated
reservations/migration and snapshot accounting described in stage 2. See
[relation identities](RELATION-IDENTITIES.md).

Slice [011b24](REGCLASS.md) implements bounded catalog-aware casts, text/binary
codecs, stored values and sequence integration from stages 3-4. Dynamic pg_class,
general regclass defaults with relation dependencies, automatic prepared replan,
and stage 5's complete import/introspection remain open.
