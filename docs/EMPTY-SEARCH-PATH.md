# Empty search path contract

The original reference investigation below is retained as historical evidence.
Implementation is now in [011b51 qualification](PREPARED-PATH-REANALYSIS.md);
consult that document for current support and remaining gaps.

This is a PostgreSQL 18.7 reference qualification, not implemented Squeal
namespace support. Squeal still rejects an empty search_path. The captured
Discourse dump remains blocked on line 16. No additional compatibility passes
are claimed.

Run `nix-shell --run 'make test-search-path-reference'`. The probe starts the
pinned reference server and uses actual TCP queries, named prepared statements
and portals. Every observation has an asserted SQLSTATE or expected row where
applicable; complete protocol events are retained.

## Observed behavior

An empty configured path has no explicit schemas, but pg_catalog remains
implicitly searched. Unqualified user tables, sequences and enum types disappear
from lookup. Qualified public names keep working. CREATE without a target schema
fails with 3F000. Missing unqualified relations fail with 42P01; missing enum types
fail with 42704. COPY and DDL use the same namespace boundary as reads.

Regclass input must respect the path. Its output qualifies a public relation
when that relation is not visible without qualification. Sequence arguments and
sequence defaults also resolve names under the active path. An explicit public
sequence default remains usable under an empty path.

Prepared statements and bound portals have different lifetimes:

- Describe and Bind reanalyze a prepared statement after a search-path change.
  A previously valid unqualified table reference then fails with 42P01.
- Restoring public allows a later Bind of that same statement to succeed.
- Qualified table references still bind and execute under the empty path.
- Previously resolved regclass constants and enum casts also require reanalysis;
  their earlier resolved identities must not bypass the new path.
- A portal bound before the change retains its resolved table and executes
  successfully after the change, inside the same transaction.

Transaction-local paths expire at commit; rollback restores the previous path,
including rollback after an unresolved lookup aborts the transaction.

These probes do not establish full namespace parity. Multiple user schemas,
roles, privileges, temporary schemas, function/operator overloading and arbitrary
search-path lists remain outside this contract. Result-type changes across a
replan and resource exhaustion need additional implementation qualification.

## Implementation sequence

1. Introduce an explicit per-session resolution context for the supported public
   and implicit pg_catalog namespaces. Pass it through parsing, binding, runtime
   casts and wire conversion. Do not put mutable session state in the durable
   catalog or use a synthetic schema name as a missing-object sentinel.
2. Apply it consistently to relation reads and writes, COPY targets, creation
   namespaces, sequences, defaults, regclass and enum type parsing. Preserve
   explicit qualification separately from identifier text. Quoted dots must not
   become schema separators.
3. Retain original prepared source and declarations so a path change can trigger
   reanalysis at Describe/Bind. Existing resolved regclass constants and enum
   identities are insufficient as a source for reanalysis. Preserve fixed result
   metadata rules and enforce the existing statement/source memory bounds.
   PostgreSQL CompleteCachedPlan stores the final inferred parameter types;
   reanalysis uses those fixed types. Squeal currently repeats inference from
   original declarations during catalog validation to preserve unknown-parameter
   occurrence ordering. Reanalysis needs explicit qualification of that distinction,
   including inferred parameters, rather than treating fresh inference as equivalent.
4. Give bound portals an immutable plan and retain their existing snapshot and
   resource accounting. Replacing a cached statement plan must not mutate older
   portal plans. Runtime casts and output formatting still need the applicable
   execution context, separately from relation targets resolved at Bind.
5. Enable the empty setting only after differential qualification of all these
   paths, including interleaved sessions, rollback, error recovery, casts through
   parameters/COPY and already-bound portals. Then replay the unchanged dump.

Current implementation boundaries: `sql/relation.rs`, `sql/engine.rs`,
`sql/engine/write.rs`, sequence/identity catalog helpers, `sql/regclass.rs`,
`sql/parser.rs`, `sql/prepared.rs`, `sql/transaction.rs`, and
`protocol/extended.rs`. The protocol currently keeps plans and a source-byte
charge, but not original query text for reanalysis. Source accounting already
includes statement plans retained by portals and should remain enforced.

Pinned source evidence: `namespace.c` distinguishes implicit search namespaces
from the creation namespace; `plancache.c` invalidates cached analysis when its
search-path matcher changes; Bind in `postgres.c` obtains a cached plan and
attaches it to the portal. The TCP observations above independently exercise
those boundaries.
