# Durable view integration

## Current acceptance audit, December 23

The sections below retain chronological implementation evidence. Earlier statements
about unsupported sorted/volatile joins and partial rows are superseded by the
later qualified checkpoints. Current engine checkpoint: `e8f4339`.

| Acceptance requirement | Evidence | Audit status |
| --- | --- | --- |
| Durable identities, bounded definitions and dependencies | Catalog encode/decode tests, graph/expansion limits, OID reservations, malformed-definition recovery | Passed |
| Transactional CREATE/REPLACE/DROP/comments and shape rules | `test-view-ddl`, prepared utilities, replacement/dependency tests, 75 publication fault scenarios | Passed |
| Current-row reads and projection/filter/LIMIT semantics | Captured badge_posts, four view read/join suites, partial-result reference/native tests, full SQL comparison | Qualified at current checkpoint |
| Transitive snapshots and prepared descriptors | Snapshot-budget and namespace tests; live Bind snapshots, changed descriptors, dropped-view reads | Qualified at current checkpoint |
| Executable recovery and rejection of malformed definitions | Append/preallocated WAL, checkpoint intervals 1/1000, corruption and publication checks | Passed, all 148 storage tests |
| Unchanged Discourse dump replay with actual next blocker | Fresh strict report creates all tables/view and imports 6,302 rows, then fails on PRIMARY KEY | Passed diagnostic, full restore remains false |

Final acceptance command: `make lint test-view-ddl test-storage` followed by
`python3 tests/strict_restore.py --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261223-durable-views/strict-final --timeout 600`.
Log: `/tmp/squeal-views-acceptance.log`. The strict diagnostic is expected to exit
nonzero at an unsupported subsequent object; its report determines whether view
integration advanced restore correctly. Full restore success is not a view-slice
acceptance claim. Audit resolved: all six criteria pass. Strict replay exits 3
at line 28985 with 42601, without timeout. Binary SHA-256:
`d0a9a624d851ff8139c1274bdb016f3941ca41dba5c53f61364fe622e34ecbfb`.
The slice is complete within its bounded native-view scope; full restore and
actual Discourse requests are subsequent gates.

## Implementation and qualification history

Native CREATE VIEW, CREATE OR REPLACE VIEW, DROP VIEW
RESTRICT, view comments and view-column comments store real bounded definitions.
Views share the relation OID namespace; replacement retains the identity and
requires the same existing output names/types, while allowing appended columns.
Drop removes comments and checks dependencies. Prepared utility parsing does not
allocate or mutate; execution reserves an identity, and rollback burns newly
reserved identities without retaining their definitions.

The catalog reads older records without a views field as an empty registry.
Definitions carry versioned encoded query data, validated against current source
identities and frozen descriptors. Catalog and delta round-trip tests execute
decoded queries against current base rows. Focused process-crash tests now cover
plain/nested view reads, replacement, comments, stable identities, committed drop and
uncommitted DDL/rows on both append and preallocated WAL, each with checkpoint
intervals 1 and 1000. Ten checksum-valid malformed definitions across append WAL
and checkpoints refuse startup (encoding, version, dependency, descriptor and
self-reference). Broader view read forms remain open.

View publication passes 75 injected crash/I/O scenarios across both WAL layouts:
create, replace and drop, with comments and base-row changes in the same
transaction. Faults are armed after setup so CREATE's earlier durable OID
reservation does not substitute for testing the definition COMMIT. Each restart
recovers a complete old or new state according to the reached durability boundary,
retains identity reservations, and accepts a subsequent commit and second restart.
No success acknowledgement precedes a paused publication point. Short writes,
disk-full and sync errors return 58030 without success and poison subsequent
database use until restart. These are process-crash and injected-I/O checks,
not physical power-loss qualification. The two publication test methods expand
into these 75 scenarios; they are included in the full storage suite's 148 tests
across 21 suites, not an additional 75 top-level tests.

The focused live DDL suite passes 23 successful conversations, 13 SQLSTATE checks
and prepared utility checks against PostgreSQL 18.7. Comment probes use computed
output expressions; catalog column-origin metadata remains a separate gap.

## Unchanged restore

The captured dump SHA-256 remains
`caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688`.
A complete diagnostic run exits with psql status 3 at line 28985:

```sql
ALTER TABLE ONLY public.access_control_lists
    ADD CONSTRAINT access_control_lists_pkey PRIMARY KEY (id);
```

Before this error, the unmodified dump creates 401 tables, 367 sequences, eight
functions and one view, and imports all 6,302 rows in 401 COPY commands. Adding
primary keys is the next measured restore gap. Full schema restore and Discourse
boot/request replay are still unqualified.

The earlier 30- and 180-second runs timed out without identifying a SQL blocker.
The successful diagnostic used a 600-second limit and retained stdout/stderr:

```sh
nix-shell --run 'python3 tests/strict_restore.py --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261221-durable-views/strict-600 --timeout 600'
```

## Read execution requirements

Plain view reads now inline bound output expressions and predicates into the
outer plan. The captured badge_posts view matches PostgreSQL's 50 output columns
and three complete rows through normal/prepared wire reads and process restart.
Column-origin metadata is excluded, as in the earlier SELECT-body qualification.
Snapshot acquisition retains the required native tables and encoded definition,
charges their metadata/data before retention, and excludes unrelated tables.
The dependency collector now traverses join trees, deduplicates repeated view
aliases and shared base tables, and validates each schema spelling before
canonicalization. Unit checks cover mixed table/view sources, empty search paths,
exact snapshot-budget rejection and retention of old rows. Plain inner joins now
use these snapshots and expand view expressions into the joined input scope.
Live checks cover Bind-time snapshots, changed prepared result shapes and a bound
read continuing after DROP VIEW. Partial portal fetch/suspension remains unsupported.

Nested plain views now retain transitive definitions and base rows in snapshots.
Replacing an inner view affects new reads while an already-bound portal retains
the old definition. Stored wildcards retain their original columns when an inner
view appends outputs. Dependency checks block dropping an inner view, but a view's
own regclass literal does not prevent dropping itself. Casts from regclass to oid
preserve dependencies on other relations.

Source expansion checks the dependency graph before recursive binding: at most
16 nested view inputs, 128 view visits, and no source cycles. Expression expansion
also checks inherited predicates, projections and retained view boundaries against
one 4,096-node budget. Unsupported recursive definitions fail explicitly; this does
not implement PostgreSQL recursive views.

Nonvolatile view bodies with LIMIT/OFFSET now retain an execution boundary.
Unsorted inputs stop when the outer consumer stops requesting rows; sorted inputs
finish their sort before returning rows. Unused outputs are pruned transitively,
except outputs needed by ordering. OFFSET still evaluates skipped projections.
Unlimited ordering and DISTINCT now retain their required execution boundaries.
Safe nonvolatile outer predicates can move below them; LIMIT/OFFSET still blocks
that movement. Prepared predicates share the outer parameter scope throughout
the executable plan, while stored definitions remain parameter-free. DISTINCT
retains even unused outputs because they affect duplicate elimination.
Unsorted views with supported volatile expressions now retain a per-row execution
boundary, including LIMIT/OFFSET. Repeated output references reuse one value;
unused volatile outputs are still evaluated. Predicates on nonvolatile outputs
can move below this boundary, but predicates referencing volatile outputs cannot.
Live UUID expressions and deliberately failing volatile casts qualify this behavior
without substituting a mock function. General nextval expressions remain unsupported.

Sorted volatile outputs now defer evaluation until after sorting when they are
not sort keys. A stopping consumer prevents evaluating later deferred outputs;
OFFSET still evaluates skipped rows. Volatile sort keys and DISTINCT inputs must
be evaluated before their results can be produced. Safe AND conjuncts can move
inward independently of volatile-dependent conjuncts, including through nested
views; OR conditions remain intact.

Live boundary checks compare 63 successful statement outcomes, 19 error
SQLSTATEs, two prepared outer-limit executions and 18 prepared pushed-filter
executions, including changed values on repeated binds, LIMIT NULL/OFFSET 0 and
nested ordering, two prepared volatile-view checks and six prepared sorted-volatile
executions including error recovery on rebind. Ordered/DISTINCT and volatile
views pass the focused recovery matrix, including deferred errors after restart.

Seven error probes expose a protocol difference: PostgreSQL sends earlier rows
before a later cast error, while Squeal buffers the full result and sends no rows
on failure. The report retains those differing rows and sets `full_wire_match`
to false. Matching error codes do not qualify partial-result streaming.

Joins that use a view as an input still fail explicitly with 0A000.
The executable observations
in `tests/view_evaluation_reference.py` establish boundaries for the next work:

- Plain views can avoid an unused nonvolatile expression that would fail.
- A view's LIMIT prevents an outer filter from being pushed below that limit.
- OFFSET consumes projected rows, including their errors; it does not merely
  skip expression evaluation.
- Volatile view outputs can execute even when not selected, and repeated output
  references must reuse one value per row. Sorting can consume more rows than
  the final page returns.
- For an ordered volatile view, PostgreSQL can defer the volatile output until
  after sorting and evaluate only the rows requested by an outer LIMIT. OFFSET
  still consumes that expression. These six observations now match Squeal;
  15 reference evaluation cases are compared in the native read suite.

The projection substitution helper preserves labels/types, CASE/IN
and scalar-array comparison scopes, rejects substitution of referenced volatile
outputs, and bounds
expression expansion across a plain-view plan. More general planner integration
must preserve outer-join null extension and prepared result-shape validation.

Validation so far: `make lint test` (356 Rust and 22 Python tests),
`make test-view-ddl`, `make test-view-reads`, targeted projection tests, the
evaluation reference probe and unchanged dump diagnostic. The final sorted-volatile
run of `make test-sql` exits 0, with 2,074 matching statements and the associated
protocol/typed-script checks. Raw logs: `/tmp/squeal-view-sorted-volatile-fixed.log`,
`/tmp/squeal-view-sorted-volatile-prepared.log` and `/tmp/squeal-view-sorted-volatile-final.log`.
Focused recovery checks:

```sh
python3 tests/storage.py StorageTest.test_view_definitions_and_reads_survive_recovery StorageTest.test_view_corruption_rejected_with_valid_checksums
python3 tests/preallocated_storage.py PreallocatedTest.test_view_definitions_and_reads_survive_recovery
python3 tests/storage.py StorageTest.test_view_transaction_publication_faults
python3 tests/preallocated_storage.py PreallocatedTest.test_view_transaction_publication_faults
```

The publication-fault checkpoint's `make lint test test-storage` run passes 351 Rust tests, 22 Python unit
tests and all 148 storage tests. Feature-enabled Clippy also passes:
`cargo clippy --all-targets --features fault-injection -- -D warnings`.
Logs: `/tmp/squeal-view-publication-faults.log`,
`/tmp/squeal-view-storage-full.log`, `/tmp/squeal-view-fault-feature-lint.log`.

Remaining gates include joined sorted/DISTINCT volatile bodies and direct volatile table functions,
partial wire results and the rest of
the application milestone. Whole upstream
coverage remains the last measured 2/235, not rerun.

## Next execution boundary

`view_execution::scan` now passes a stopping consumer through single view inputs;
nonblocking views project only requested rows. Sorted/distinct inputs retain their
input materialization, but deferred outputs honor the same stopping consumer.
This is execution streaming, not wire-result streaming.
The ordinary base-table path still materializes join inputs. Joins retaining
view projection/filter boundaries now use stopping nested scans, described below.

The initial `make test-view-join-reference` recorded 16 PostgreSQL observations
and diagnostic native outcomes. Constants and COALESCE outputs on an unmatched LEFT JOIN side
become NULL. Unused nonvolatile expressions can be pruned. In the measured LEFT
JOIN plan, a required failing computed expression is evaluated on the right input
even when its source row would not match; the corresponding inner-join projection
can avoid that row. Volatile output reuse and NULL extension are recorded too.
The plain and unsorted volatile outer-join observations are now qualified.
A blanket eager projection or blanket post-match projection
would violate these observations.

The joined-source snapshot checkpoint passes `make lint test test-view-reads`
(352 Rust/22 Python tests), `make test-view-join-reference` and `make test-sql`.
The latter retains 2,074 matching statements plus the associated formatter,
protocol and typed-script checks. Logs: `/tmp/squeal-joined-view-snapshot-checks.log`
and `/tmp/squeal-joined-view-snapshot-final.log`.

## Plain inner joins

Plain nonvolatile views now expand through inner join trees and comma-separated
sources. Column mappings account for the difference between a view's output width
and its physical inputs. ON clauses, outer projections, predicates and ordering
retain their respective scopes, including ANY and IN expressions. Unused computed
outputs stay unevaluated; required outputs execute after the matching/filtering
steps. Expanded physical inputs remain bounded to 512 columns and the shared
expression-node budget still applies.

The live join suite qualifies 17 row/SQLSTATE comparisons, six prepared executions
including error recovery/rebind, two Bind-time snapshot checks and two changed
result-shape checks against PostgreSQL. Recovery checks execute a nested-view join
after process restart on both WAL layouts with checkpoint intervals 1 and 1000.
These comparisons do not claim column-origin metadata or full error-message parity.

Source-free view joins and nonvolatile sorting, DISTINCT and pagination are now
supported as described below. Unsorted volatile joined views now retain values
across rescans. Sorted/DISTINCT volatile view bodies and direct volatile table
functions remain unsupported.
Existing seven partial-row-before-error differences also remain unqualified.

Commands: `make lint test test-view-join-reference`, `make test-view-reads`,
`python3 tests/storage.py StorageTest.test_view_definitions_and_reads_survive_recovery`,
and `python3 tests/preallocated_storage.py PreallocatedTest.test_view_definitions_and_reads_survive_recovery`.
Logs: `/tmp/squeal-inner-view-joins-live.log` and
`/tmp/squeal-inner-view-joins-final.log`.
The final `make test-sql` also passes: 2,074 statements, 26,896 formatter
comparisons and the associated protocol/script checks. The whole upstream
schedule and unchanged dump were not rerun for this read-planner checkpoint.

## Plain LEFT JOIN views

Nullable view outputs now retain a projection boundary. Constants and COALESCE
outputs become NULL together with an unmatched row, and unused outputs are pruned
through the whole join tree. Planner-created boundaries borrow their parent's
relation/type registry during execution instead of cloning the catalog registry
for every join/filter node.

Joins containing these boundaries use stopping nested scans. Empty left inputs
and a literal false/NULL ON condition do not evaluate the right input. An unsorted
outer LIMIT can stop before a later failing right-side expression; ORDER BY still
requires all its input. Candidate rows and bytes remain bounded, including when
ON rejects the candidates. A real 101-by-101 join tests the row-work limit, early
LIMIT stopping and false-ON null extension.

Nonvolatile WHERE conjuncts referencing a single input can move into that input.
Nullable-side pushdown is conservative: supported comparisons must reject NULL,
and the original outer predicate stays in place to reject newly unmatched rows.
Volatile table-function inputs, like volatile view projections, remain unsupported
inside these joined plans until rescan/value-reuse behavior is implemented.

The joined LIMIT-2 error probe exposes another partial-wire-result difference:
PostgreSQL sends the first row before a later 22P02; Squeal sends only the error.
The join report retains both outcomes separately. This is additional to the seven
existing view boundary probes and does not receive a full-result pass.

Qualification now covers 37 row/SQLSTATE comparisons (18 plain/inner reads and
19 LEFT JOIN statements), six prepared inner executions and twelve prepared
outer executions, plus the two existing Bind-time snapshot and two changed-shape
checks. Cases include a stored view with a LEFT JOIN body, nested joins, false ON,
empty filtered input, safe right-side filtering, deferred errors under LIMIT and
registry-dependent regclass output. Both WAL layouts with checkpoint intervals
1 and 1000 retain computed-output NULL extension after restart.

Final commands: `make lint test test-view-join-reference test-view-reads`,
`python3 tests/storage.py StorageTest.test_view_definitions_and_reads_survive_recovery`,
`python3 tests/preallocated_storage.py PreallocatedTest.test_view_definitions_and_reads_survive_recovery`,
and `make test-sql`, followed by final formatting/lint. All pass: 354 Rust and
22 Python tests; 2,074 differential statements, 26,896 formatter samples and the
associated protocol/script checks. Logs: `/tmp/squeal-outer-view-final.log` and
`/tmp/squeal-outer-view-final-lint.log`. The whole upstream schedule and strict
dump replay were not rerun for this checkpoint.

## Joined nonvolatile execution boundaries

Joined views now retain nonvolatile ORDER BY, DISTINCT, LIMIT/OFFSET and
source-free inputs. Projection pruning preserves DISTINCT's inputs, and filters
cannot cross pagination. Constant and empty source-free views retain their real
cardinality, including NULL extension under LEFT JOIN. Volatility is checked
recursively so a nested LIMIT view cannot hide expressions that must retain values
across rescans.

The view scan path also has a bounded build-side equality join. For an INNER JOIN
whose condition is equality between columns of the same bound type, it builds an
ordered lookup of the right input before producing matches. NULL keys do not
match; duplicate keys retain every matching row. The first left row triggers the
build, so an empty left input does not evaluate an unused right input. Other join
conditions and LEFT JOIN retain stopping nested scans. This uses an ordered map,
not PostgreSQL's hash table, and is not a claim of cost-based planner parity.

This distinction matters for evaluation: the pinned reference selects a Hash Join
for the limited-view INNER JOIN probe, consuming the bad second input row before
the outer LIMIT 1. Its LEFT JOIN counterpart can stop after the first match.
Neither blanket eager evaluation nor blanket nested scanning matches both cases.
The temporary lookup charges retained rows, keys and bookkeeping, while candidate
row/byte limits also bound duplicate-key matches.

`make test-view-join-boundaries` passes 27 successful row comparisons, six error
SQLSTATE comparisons, sixteen prepared executions and 27 reads after restart.
Checks include pagination/filter placement, DISTINCT cardinality, unused-output
pruning, NULL/duplicate keys, numeric scale equality, float NaN/signed-zero keys
and text keys. The typed-key queries use text tie breakers for equal numeric
values with different display scales. Existing view and joined-view suites pass.
Focused recovery checks also join limited/ordered views under both WAL layouts
with checkpoint intervals 1 and 1000. These checks do not erase the eight existing
partial-wire-row probes or qualify joined volatile expressions.

Final qualification passes `make lint test` (354 Rust/22 Python tests),
`make test-view-join-boundaries test-view-join-reference test-view-reads`,
the focused append/preallocated view recovery methods, and `make test-sql`
(2,074 statements, 26,896 formatter samples and associated protocol/scripts).
Logs: `/tmp/squeal-joined-view-barriers-final.log` for lint/unit checks and
`/tmp/squeal-joined-view-barriers-live-final.log` for the final live/recovery/SQL
checks. The first log also records the ambiguous numeric-order test failure;
the corrected deterministic comparison passes in the second. Reference plan
observations are in `/tmp/squeal-join-barrier-reference.jsonl`.

## Resumable view inputs and unsorted volatility

Joined scans now use resumable cursors. A view retains produced rows and its input
position. Rewinding replays retained values; reaching the end of those values
continues the original input instead of reevaluating it. Completion and errors are
remembered, and a new query execution gets a fresh cursor. SQL LIMIT/OFFSET,
filtering and projections advance only when the consumer requests another row.

This enables unsorted volatile joined views, including nested, limited, offset and
source-free inputs. UUID values remain identical across rescans within one
execution and are regenerated on rebind. Unused volatile outputs still execute;
safe filters can avoid rows, while volatile-dependent filters remain outside.
The kernel replay test stops before a later error, rewinds and resumes repeatedly,
then verifies the same retained values and error boundary. A separate test covers
96 source aliases through an iterative Cartesian-product cursor with one shared
candidate-work budget, avoiding a recursive chain for comma-separated sources.

`make test-view-join-volatile` qualifies seven successful row comparisons, two
error SQLSTATEs, twelve value-reuse checks and twelve prepared executions, including
error recovery. The original volatile LEFT JOIN observation now also passes in
`make test-view-join-reference`. Recovery checks verify reuse with explicit and
comma joins under both WAL layouts with checkpoint intervals 1 and 1000.

Two additional volatile-join probes retain their partial-wire-row differences:
PostgreSQL sends the first row before a later error; Squeal still buffers the
top-level result. The cursor work does not qualify portal suspension or wire
streaming. Joined sorted/DISTINCT volatile view bodies still need resumable
deferred output evaluation; direct volatile table functions remain guarded too.

Final qualification: `make lint test test-view-join-volatile test-view-join-boundaries test-view-join-reference test-view-reads`,
the focused append/preallocated view recovery methods, and `make test-sql` all
pass. Counts: 356 Rust/22 Python tests, 2,074 differential statements and 26,896
formatter samples plus protocol/scripts. Log: `/tmp/squeal-view-cursor-qualified.log`.
The unchanged dump and whole upstream schedule were not rerun; PRIMARY KEY and
actual Discourse requests remain subsequent application gates.

### Resumable sorted outputs

Sorted selection now retains its materialized inputs and resumes deferred
projection one row at a time. Joined sorted and DISTINCT volatile views no longer
require the planner rejection, and direct volatile input-error table functions
use the existing per-execution cursor cache.

Live PostgreSQL comparisons pass for deferred versus nested volatile projections,
sort-key and DISTINCT errors, OFFSET consumption, and repeated UUID values across
join rescans. The expanded volatile suite records 9 row comparisons, 8 error
SQLSTATE checks, 20 reuse checks and 12 prepared executions. Three cases still
record partial rows before errors from PostgreSQL that Squeal buffers away.
Lint and 356 Rust/22 Python tests passed; all four view read/join targets passed.
Logs: `/tmp/squeal-sorted-volatile-checks.log` (the first live probe exposed the
unsupported table-function alias syntax), `/tmp/squeal-sorted-volatile-live.log`
(corrected qualified-name probe and all four live targets passed).
Full SQL and focused recovery qualification passed in
`/tmp/squeal-sorted-volatile-final.log`: `make test-sql` followed by
`python3 tests/storage.py StorageTest.test_view_definitions_and_reads_survive_recovery`
and the equivalent `PreallocatedTest` method. Both recovery methods cover
checkpoint and WAL-only restoration, including joined deferred outputs that stop
before an error with LIMIT 1 and encounter it with LIMIT 2. Full schema import
and actual Discourse requests remain unqualified; partial-result protocol
behavior is the next view gate.

### Partial-result protocol contract

`make test-partial-result-reference` pins four PostgreSQL-only conversations:
simple Query and extended Execute, each with implicit and explicit transactions.
A two-row view whose second cast fails sends the first DataRow before 22P02,
without CommandComplete. After ReadyForQuery, implicit execution is idle;
explicit execution remains failed, rejects another SELECT with 25P02, and
recovers after ROLLBACK. Raw events are retained in the report.
The initial run passed in `/tmp/squeal-partial-result-reference.log` on December 23.
This earns no Squeal compatibility credit. Native implementation must preserve
these outcomes through engine, transaction and protocol layers, including typed
result encoding and the existing bounded result-memory limits.

Native partial-result integration is now under qualification. The engine retains
produced rows with a terminal error and no command tag. Simple Query and extended
Execute propagate that outcome while failing the transaction normally; extended
execution discards subsequent messages until Sync. `make test-partial-results`
passes the same four reference cases on Squeal. Lint, 357 Rust tests and 22 Python
tests pass in `/tmp/squeal-partial-both.log`. Broader view and SQL comparisons are
recorded in `/tmp/squeal-partial-regressions.log`; this is not yet a completed gate.
Single-view and volatile-join partial-row probes now match. The plain join suite
stops on `SELECT l.id,v.value FROM left_rows l LEFT JOIN risky v ON l.id=v.id WHERE v.value=10`:
both engines return 22P02, but PostgreSQL returns no rows and Squeal returns
`1,10` first. Investigate reference join planning and null-rejecting outer-filter
reduction before qualifying this path. The remaining targets, including full SQL,
did not run after that failure.

Reference EXPLAIN confirms that the null-rejecting `WHERE v.value=10` reduces the
LEFT JOIN to a Hash Join, with the risky filter on its build input. The unfiltered
reference uses a Merge Left Join. Squeal's conservative comparison-based
null-rejection proof now also reduces the join to INNER, allowing the existing
bounded equality lookup to build its input before output. This follows the
outer-join reduction in PostgreSQL `prepjointree.c`, not a general cost-planner
implementation. Qualification is running in `/tmp/squeal-partial-join-reduction.log`.

The reduction qualification completed successfully: lint, unit tests and all four
view suites pass with zero recorded partial-row gaps. Those probes now assert
row equality on errors rather than merely reporting differences. Transaction-local
bytea formatting exposed another boundary: failing the transaction rolls settings
back before encoding buffered rows. Protocol delivery now uses the pre-command
output context for a partial failure, while successful commands retain the current
context. Both reference and native formatting checks pass in
`/tmp/squeal-partial-final.log`; the full SQL run in that log is still active.
The binary partial-row and discard-until-Sync cases added afterward require a
fresh `make test-partial-result-reference test-partial-results` run.

Full SQL qualification completed successfully: 2,074 differential statements and
the formatter/protocol/script checks pass in `/tmp/squeal-partial-final.log`.
The fresh binary and discard-until-Sync cases pass on PostgreSQL and Squeal in
`/tmp/squeal-partial-binary.log`. Final strict view assertions and focused recovery
are running in `/tmp/squeal-partial-recovery.log`. Partial output remains bounded
and buffered until execution ends; this does not implement asynchronous streaming,
portal suspension, or PostgreSQL's full planner.

Final strict assertions and focused recovery completed successfully in
`/tmp/squeal-partial-recovery.log`, including both WAL layouts and checkpoint
intervals 1/1000. The partial-result checkpoint is qualified: 357 Rust/22 Python
tests, all four view suites, both protocol modes with transaction recovery,
transaction-local text formatting, binary rows, discard-until-Sync, and full SQL
differential checks pass. Whole upstream tests and strict dump restore were not
rerun for this checkpoint. Slice acceptance audit remains open; full import still
requires primary keys and the later dump objects, and Discourse boot is unqualified.
