# Named statements, portals, and suspension audit

`tests/portal_reference.py` records 26 disposable PostgreSQL 18.7 conversations
in `evidence/runs/007h-portal-reference.json`. These are reference observations,
not Squeal compatibility passes. The runner reuses the bounded wire decoder,
records complete frontend/backend payloads, verifies the pinned server version,
and terminates its temporary cluster on success or failure.

```sh
nix-shell --run 'python3 tests/portal_reference.py > evidence/runs/007h-portal-reference.json'
```

## Names and lifetime

| Case | Measured result |
| --- | --- |
| Parse an existing named statement | 42P05; original statement survives and executes its original query after Sync |
| Bind an existing named portal | 42P03; an implicit transaction abort removes portals but preserves the statement |
| Named statement followed by simple Q or unnamed Parse | Named statement survives |
| Statement prepared inside BEGIN, then ROLLBACK | Statement survives and can be rebound |
| Implicit Sync | Portals removed; statements retained |
| Sync inside explicit BEGIN | Bound portal retained and describable |
| Close named statement | Existing bound portal still executes; Describe statement returns 26000 |
| ROLLBACK | Transaction's portals removed; Describe portal returns 34000 |

A statement registry and portal registry therefore need separate ownership.
An existing portal must own or reference an immutable prepared representation;
closing or replacing its statement cannot silently change its query.

## Failed explicit blocks preserve portal registrations

Error cleanup differs from transaction-end cleanup. Five focused cases cover
bound and completed SELECT portals, bound and completed INSERT portals, and an
unnamed SELECT portal whose statement error occurs in a separate named Parse.

- An existing SELECT portal's Describe returns 25P02 in the failed block.
- An existing NoData INSERT portal's Describe still returns NoData.
- A missing portal's Describe returns 34000 even in the failed block.
- Bind to an existing portal name fails 25P02 before checking for duplicate
  portal name 42P03, because its ordinary statement cannot bind in a failed block.
- Close an existing portal succeeds; its subsequent Describe returns 34000.
- The same retention applies to previously bound unnamed portals. It is not
  exclusively a named-portal rule.

This does not retain a usable executor or the transaction's locks. A bounded
implementation can retain failed registration metadata, including whether the
portal returns data, while releasing parameters, catalog snapshots, and
execution state. ROLLBACK/failed COMMIT finally removes these registrations.
Do not replace failed-block Describe lookup with an unconditional 25P02: a
missing portal must still be distinguishable.

## Suspension must stop execution, not only stop output

| Execution over three rows | Measured result |
| --- | --- |
| Four consecutive Execute(max_rows=1) calls | First three each emit one row and PortalSuspended; fourth emits `SELECT 0` |
| Execute(3), then Execute(0) | Three rows and PortalSuspended; then `SELECT 0` |
| Execute(1), Execute(0), Execute(0) | One row and PortalSuspended; two rows and `SELECT 2`; then `SELECT 0` |

Reaching an exact positive row limit does not establish exhaustion. Completion
counts rows returned by the current Execute, not the portal's lifetime total.

The decisive runtime case scans a table containing 2 then 0 with
`SELECT 10 / n FROM error_probe`. Execute(1) returns 5 and PortalSuspended.
Only the next Execute raises division-by-zero 22012. Evaluating the entire
SELECT at the first Execute and slicing its resulting rows would fail this
behavior. Blocking operators can legitimately evaluate ahead; that is not a
reason to force every scan/projection through eager execution.

Snapshot behavior is also visible. A portal selects rows 1, 2, 3; Execute(1)
returns 1. An interleaved INSERT adds 4 inside the same explicit transaction.
Resuming the portal returns only 2 and 3, with `SELECT 2`. After commit, a new
query sees all four rows. A resumed query must not be rebound to the latest
catalog or rerun from the start over current data.

Two additional cases establish that the snapshot starts at Bind, before the
first Execute. Bind a SELECT over rows 1 and 2, insert 3, then execute the
original portal: it returns only 1 and 2. This holds both when INSERT is a
simple Query inside an explicit block and when INSERT executes through another
named portal in the same implicit cycle. A fresh query after commit sees all
three. Capturing a snapshot only at the first Execute is therefore insufficient
even when Execute always requests all rows.

The snapshot also keeps referenced relations in use. DROP of a table used by
an already-bound SELECT portal raises 55006, `being used by active queries in
this session`. Both another portal's DROP and simple Query DROP inside an
explicit block produce this result. A fully executed SELECT portal still blocks
DROP; exhausting its rows does not release that dependency. Close the SELECT
portal first, and the same DROP succeeds. A retained catalog snapshot alone
must not make an otherwise forbidden same-session DROP silently succeed.

Recommendation: separate bounded named retention from streaming execution.
Keep positive Execute row limits explicitly unsupported until an owned,
resumable executor preserves snapshot and incremental error timing. A vector
of already-evaluated output rows is not an adequate cursor implementation.

## Prepared schema revalidation

The probes prepare a named SELECT, end the implicit transaction, then change
its relation before describing/binding:

- Drop and recreate with the same column name and type: Describe and Bind
  succeed, and Execute reads the replacement table's newly inserted value 7.
- Recreate the output column with a different type: both Describe and Bind
  reject with 0A000, `cached plan must not change result type`.
- Drop without recreating: Bind rejects with 42P01, relation does not exist.

A permanent stale-plan error for every same-schema recreation would be a
bounded limitation, not PostgreSQL parity. A safe bounded path can reprepare
from stored SQL against current catalog state and compare the fixed result
descriptor while retaining the original parameter contract. Do not silently
reuse old table contents or update a bound portal's snapshot. Full dependency,
search_path, privilege, and plan-cache behavior remains beyond these cases.

## Pinned source basis

All paths are under `.cache/reference/postgresql-18.7/`:

- `src/backend/tcop/postgres.c`: named Parse storage and duplicate checks;
  Bind's failed-transaction guard precedes portal creation. Describe resolves
  a portal before rejecting data-returning descriptions in failed blocks.
- `src/backend/utils/mmgr/portalmem.c`: `AtAbort_Portals` marks unfinished
  portals failed, releases cached plans/resources and executor child contexts,
  but retains portal structures. `AtCleanup_Portals` removes them when the
  aborted transaction is ended. `PortalErrorCleanup` does not simply erase
  every registration at every error.
- `src/backend/tcop/pquery.c`: `PortalStart` establishes the query snapshot;
  `PortalRunSelect` executes under that registered snapshot, tracks position,
  and sets atEnd only when fewer than the requested rows were produced (or
  execution requested all rows). `PortalRun` reports that invocation's count.
- `src/backend/utils/cache/plancache.c`: `RevalidateCachedQuery` reanalyzes
  invalid queries and rejects changes to a fixed result descriptor.
- `src/backend/commands/tablecmds.c`: `CheckTableNotInUse` checks relation
  references; `src/backend/catalog/heap.c` invokes it for DROP TABLE, rejecting
  the operation while queries in the same session retain the relation.

Name/SQL/parameter capacity limits are Squeal resource policies and should be
tested separately. This audit does not establish holdable cursors, savepoints,
COPY, cancellation, arbitrary result codecs, or full PostgreSQL cache parity.
