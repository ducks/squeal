# Squeal implementation slices

Slice 000 is complete: the reference baseline passes all 235 unchanged upstream
tests. Slices 001 and 002 are complete: Squeal serves psql, stores volatile tables,
and passes the complete unchanged boolean test (1/235). Slice 003 is complete:
explicit transactions use a documented serialized model. Slice 004 adds versioned
WAL, checkpoints and process-crash recovery. The upstream transaction file does
not pass yet. Slice 005a implements SELECT pagination as the first bounded part
of the SQL/catalog work in 005. Slices 005b and 005c add typed NULL and comparison
expressions. Further SQL work follows real query evidence.
Slice 010 independently verifies comments, bringing the score to 2/235.
Slices 021 through 026 raise the verified total to 8/235.
Slice 033 raises the verified total to 10/235.
Slice 037 raises the verified total to 14/235.
Slice 051 raises the verified total to 15/235.
Slice 058 raises the verified total to 17/235.
Slice 067 raises the verified total to 19/235.
Slice 073 raises the verified total to 20/235.
Slice 084 raises the verified total to 23/235.
Slice 089 raises the verified total to 27/235.
Slice 099 raises the verified total to 28/235.
Slice 105 raises the verified total to 30/235.
Slice 111 retains 30/235 with improved table, enum and planner coverage.
Slice 117 retains 30/235 with enum ordering, correlated lookups and explicit B-tree operator classes.
Slice 123 retains 30/235 after scan preferences, row comparisons and constraint discovery.
Slice 133 raises the verified total to 39/235.
Slice 146 raises the verified total to 46/235.
Slice 152 raises the verified total to 56/235.
Slice 175 raises the verified total to 60/235.
Slice 216 raises the verified total to 76/235.
Slice 310 raises the verified total to 101/235.
See [current evidence](../docs/STATUS.md).

## Active Discourse work

011b172 through 011b174 cover [multi-word and quoted search](../docs/DISCOURSE-PHRASES.md)
and check phrase distances after restart.

011b168 through 011b171 verify [ranked topic search](../docs/TOPIC-RANKING.md)
with simple CASE, row numbering and weighted scores.

011b163 through 011b167 add [search matching and ranking](../docs/QUERY-MATCH.md).

011b158 through 011b162 cover [signed-in tags and search indexing](../docs/DISCOURSE-REPLY.md#signed-in-tags-and-indexing).

011b157 verifies [live index discovery](../docs/INDEX-CATALOG.md#live-index-definitions)
and removes the schema cache dump requirement for authenticated requests.

011b151 through 011b156 verify [browser login, reading state and posting](../docs/DISCOURSE-REPLY.md)
through reload and Squeal restart.

011b148 through 011b150 add [UPDATE and DELETE](../docs/ROW-MUTATIONS.md).
Both WAL layouts matched 99 PostgreSQL observations each. A disposable
copy of the Discourse restore passed direct SQL edits and deletion with
rollback and restart.

011b143 through 011b147 [browser navigation](../docs/BROWSER-TOPICS.md)
verify the latest HTML page and all three listed topics through Chromium.
This work follows release 20261227. It covers development asset writes,
parenthesized UNION inputs and theme ordering. Original dependency locks,
plugins and a fully read-only database remain open.

011b133 through 011b135 [tag visibility](../docs/TAG-VISIBILITY.md) add
uncorrelated IN and NOT IN subqueries and derived tables. The full query
matched 41 observations per WAL layout. The development Rack request for
GET /latest.json returned HTTP 200 with topic IDs 5, 10 and 8.
011b136 [COUNT](../docs/COUNT.md) handles the filtered post count for /t/5.json.
011b137 [integer MAX](../docs/INTEGER-MAX.md) returns the last visible post number.
011b138 [post ages](../docs/INTERVAL-EPOCH.md) and 011b139
[random ordering](../docs/RANDOM-ORDER.md) let the request reach the recursive
subcategory lookup.

011b140 through 011b142 add [recursive traversal](../docs/RECURSIVE-CTE.md),
[NULL-safe comparisons](../docs/DISTINCT-FROM.md) and [integer MIN](../docs/TOPIC-LINKS.md).
On the restored development forum, all three listed topics returned HTTP 200
with the expected five posts.

011b128 through 011b132 [tag counts](../docs/TAG-COUNTS.md) cover UNION,
UNION ALL, GROUP BY and integer SUM. Populated tag queries matched
PostgreSQL in 80 observations per WAL layout.

011b124 through 011b127 [primary key discovery](../docs/INDEX-CATALOG.md)
verified 379 primary keys and 22 tables without one. A development
Discourse instance initialized against Squeal with updated dependencies
and plugins disabled.

011b118 through 011b123 [column discovery](../docs/COLUMN-CATALOGS.md) let
ActiveRecord read 3,716 columns across 401 restored tables. The adapter
maps embeddings to String.

011b115 through 011b117 [type discovery](../docs/TYPE-DISCOVERY.md) cover
all 38 named types, two catalog vectors and five information_schema domains.
The pinned reference verifies 107 type records. Discovery with live type IDs
finds 55 of 58 element names. Arrays of hstore and restored enums and the
wider input routine inventory remain open. Four strict comparisons differ.

011b114 [type discovery](../docs/TYPE-DISCOVERY.md) verifies 64 built-in types and their input routines against PostgreSQL. All six ranges are present. Four captured inventories still differ.

011b113 is complete on `feature/discourse-boot-replay` for pg_class,
current_schemas and the [first boot connection](../docs/DISCOURSE-BOOT-REPLAY.md).
The pg_type and pg_proc results still differ on four queries.

011b112 is complete on `feature/foreign-keys`. The [unchanged dump](../docs/FOREIGN-KEYS.md)
restores through all 32 foreign keys. Application replay remains open.

011b111 is complete on `feature/trigger-attachments` for BEFORE row triggers
on INSERT and COPY.

011b110 is complete on `feature/text-like` for text pattern predicates.

011b109 is complete on `feature/char-length-predicate` for partial indexes.

011b108 is complete on `feature/coalesce-unique-keys` for category uniqueness.

011b107 is complete on `feature/left-btree-keys` for text prefix keys.

011b106 is complete on `feature/text-left` for the left function.

011b105 is complete on `feature/jsonb-btree-keys` for ordinary expression keys.

011b104 is complete on `feature/jsonb-field-text` for JSONB field extraction.

011b103 is complete on `feature/lower-ordinary-keys` for C-locale lower ordering.

011b102 is complete on `feature/date-unique-keys` for daily uniqueness.

011b101 is complete on `feature/md5-unique-keys` for md5 expression keys.

011b100 is complete on `feature/brin-timestamps` for BRIN minmax summaries.

011b99 is complete on `feature/float-btree-keys` for real and double precision keys.

011b98 is complete on `feature/date-btree-keys` for ordinary date keys.

011b97 is complete on `feature/index-predicate-text` for direct text casts
in partial btree predicates.

011b96 is complete on `feature/lower-unique-keys` for unique lower expressions.

011b95 is complete on `feature/partial-unique-indexes` for partial unique indexes.

011b94 is complete on `feature/btree-include` for non-key payloads in
ordinary btree indexes.

011b92 and 011b93 record PostgreSQL trigger attachment and foreign key
contracts. See 011b111 and 011b112 for native enforcement.

011b91 implements single-column GIN indexes on tsvector lexemes.

011b90 is complete on `feature/btree-key-order` for per-column direction
and NULL placement in ordinary btree indexes.

011b89 is complete on `feature/partial-btree-indexes` for ordinary
btree indexes with immutable WHERE predicates.

011b88 is complete on `feature/gin-array-indexes` for single-column
integer array GIN indexes.

011b87 is complete on `feature/btree-indexes`. The unchanged dump now
creates ten indexes and stops at the first GIN index on line 32086.

011b86 is complete on `feature/unique-indexes`. Named and generated unique
btree column indexes enforce both NULL policies through writes and recovery.
Unchanged replay creates three unique indexes and stops at the nonunique
`CREATE INDEX by_link` on line 32037.

011b85 is complete on `feature/primary-keys`: durable typed primary-key
constraints, atomic existing-row validation, INSERT/COPY enforcement, lifecycle
and recovery. Native DDL, prepared writes, COPY, typed equality and publication
recovery are implemented and qualified in focused tests. Unchanged restore
passes the primary-key section and stops at CREATE UNIQUE INDEX, line 32016.
Final integration passes 153 storage tests and 2074 SQL comparisons; focused
qualification includes 103 live comparisons, COPY and prepared writes.

011b84 is complete: real view definition DDL/comments and transactional
identities advance unchanged restore to PRIMARY KEY at line 28985, after all
401 tables and 6,302 rows. Plain and nested views now have bounded native reads,
transitive snapshots and focused recovery qualification. Single-source reads now
preserve LIMIT, ordering, DISTINCT and volatile-output boundaries. Nonvolatile
joined views also retain sorting, DISTINCT, pagination and source-free inputs.
Volatile joined views now reuse values across resumable scans, including sorted
and DISTINCT bodies and direct volatile table functions. Partial-result protocol
checks and the final acceptance audit pass. View
publication passes the crash/I/O matrix on both WAL layouts. Primary-key
constraints are the observed subsequent restore blocker, not yet implemented.

011b83 freezes source OIDs, typed attributes and output descriptors in a bounded
native query representation, qualified against the captured SELECT after
serialization. Next: durable catalog definitions, relation identities, read
expansion, transitive snapshots and DDL/dependency/recovery integration. The
query kernel does not yet expose CREATE VIEW or advance the full restore gate.

011b82 qualifies 512-column join sources with unchanged output/table and
row/payload limits. The unchanged captured badge_posts SELECT returns matching
50-column results and three filtered posts before/after native restart. Next:
durable view identity, bound definitions, dependencies and read expansion. The
full unchanged dump still stops at CREATE VIEW, line 2131.

011b81 implements ARRAY constructors with nested shape validation, explicit cast
propagation and resource limits. The exact captured view SELECT now reaches a
join-width limit: reference accepts 50 output columns, native rejects its joined
source width with 54000. Qualify wider bounded joins next, then durable views.

011b80 adds scalar ANY/SOME/ALL comparisons over native typed array values and
parameters. ARRAY constructors remain next, followed by durable views. The
unchanged dump still stops at CREATE VIEW; this expression work adds no full
restore or application qualification.

011b79 implements bounded grouped joins and implicit relation aliases. Live
outer-join grouping, alias resolution, prepared reads and depth-limit checks
pass alongside the SQL regression suite. ARRAY/ANY expressions and durable
native views remain next; the unchanged restore blocker is still CREATE VIEW.

011b78 captures the [view contract](../docs/VIEW-CONTRACT.md) against pinned
PostgreSQL, including the unchanged badge_posts definition and real rows.
Next: parenthesized joins/implicit aliases, ARRAY/ANY expressions, then durable
view identity, dependencies and native read expansion. Reference observations
do not advance the native whole-file score or qualify full restore.

011b77 adds [table and column comments](../docs/RELATION-COMMENTS.md), following
011b76 default storage settings. Unchanged restore passes the comments and
reaches CREATE VIEW public.badge_posts at line 2131. Durable views and their
query expressions are the next measured blocker; trigger attachment/writer
integration and actual Discourse boot remain separate required gates.

011b75 adds [durable trigger functions](../docs/TRIGGER-FUNCTIONS.md), following
the 011b72 reference contract, 011b73 dollar-string lexer and 011b74 native body
interpreter. The unchanged dump creates all eight functions and next stops at
default_tablespace, line 216. Trigger attachment and writer execution are still
required before claiming complete schema restore or application boot.

011b70 introduces [identity-bearing halfvec descriptors](../docs/HALFVEC-IDENTITIES.md).
Legacy stores recover as OID 8000; new metadata retains explicit identity and
dimension independently. Cross-identity casts and unregistered stored/bound
identities fail. Next is actual catalog ownership and dynamic vector registration;
bootstrap halfvec remains preprovided and strict restore remains at vector line 75.

011b69 freezes four [real legacy halfvec stores](../tests/fixtures/legacy-halfvec/README.md)
from pre-migration 3c01f4c. Both WAL layouts and checkpoint modes preserve old
identities, typed defaults, signed zero and rollback through recovery and new
writes. These immutable fixtures guard the upcoming catalog-owned type migration.
Engine behavior and the strict restore boundary at vector line 75 are unchanged.

011b68 implements [native dense-vector values](../docs/VECTOR-PRIMITIVES.md):
430 text, 1,024 binary and 203 ordering comparisons match pinned pgvector.
Next are catalog-owned vector/halfvec identities with explicit legacy recovery,
then real extension installation. No SQL integration or restore advancement is
claimed yet; the unchanged dump remains blocked at vector line 75.

011b67 records the [vector extension contract](../docs/VECTOR-EXTENSION-CONTRACT.md):
113 reference SQL observations and 22 binary cases establish type ownership,
rollback/conflicts and dense-vector behavior. Existing bootstrap halfvec needs
explicit legacy compatibility before catalog-owned installation. Next are native
dense-vector values and type identity integration. No new Squeal pass credit;
strict restore remains at vector line 75.

011b66 integrates [native unaccent(text)](../docs/UNACCENT.md), durable
extension/function identities, comments and recovery. The unchanged dump now
passes unaccent and stops at CREATE EXTENSION vector, line 75. Next is real
pgvector extension integration; full restore and actual Discourse boot remain
unqualified.

011b65 qualifies [native default unaccent transformation](../docs/UNACCENT.md):
3,075 live PostgreSQL comparisons cover all 2,661 rules and mixed Unicode.
Next are durable extension/function identities and SQL integration. Strict
restore remains blocked at unaccent line 61 until that integration is real.

011b64 adds [native pg_trgm scalar integration](../docs/PG-TRGM.md), including
durable extension/function identities, real comments, SQL execution and recovery.
Strict unchanged restore passes its installation/comment and stops at line 61
on CREATE EXTENSION unaccent. Native unaccent is the next measured blocker;
full restore and actual Discourse boot/request replay remain unqualified.

011b63 implements [real/float4](../docs/FLOAT4.md), the actual OID 700 binary32
result type required by pg_trgm. Casts, formatting, wire values and durable
recovery are qualified. Next is native extension registration and scalar SQL
dispatch. Strict unchanged restore remains at pg_trgm line 47.

011b62 implements [native trigram primitives](../docs/TRIGRAM-PRIMITIVES.md):
420 extraction and 308 exact float4 pair comparisons pass. Integration needs
the real float4 SQL type, durable extension identities and SQL dispatch.
CREATE EXTENSION pg_trgm remains unsupported until that work is qualified.

011b61 records the [pg_trgm reference contract](../docs/PG-TRGM-CONTRACT.md):
239 PostgreSQL-only cases establish C-locale extraction, float4 results,
threshold and lifecycle behavior. Next is bounded native extraction/similarity,
then real extension installation and SQL integration. No Squeal pass is awarded
by this reference-only slice.

011b60 completes [extension comments](../docs/EXTENSION-COMMENTS.md), including
real pg_description rows, transactional removal, legacy loading and durable
recovery. Strict unchanged restore now stops at line 47 on CREATE EXTENSION
pg_trgm. Native trigram behavior is the next measured extension gap; full restore
and actual Discourse boot/request replay remain unqualified.

011b28 completes CURRENT_TIMESTAMP/now() and stored clock defaults. 011b29 adds
exact finite numeric values; 011b30 implements named table CHECK enforcement.
011b31 qualifies 128-column tables and the unchanged 85-column user_options
CREATE/COPY with all three rows, including restart and PostgreSQL comparison.
011b32 adds typed tsvector values and qualifies all 31 retained rows in the three
populated search tables, using their original CREATE/COPY blocks. Independent
original CREATE acceptance was 385/401. 011b33 qualifies typed UUID values and
text/binary wire values, clearing three more declarations for 388/401. The fourth
UUID table still requires gen_random_uuid() as its default. 011b34 qualifies
numeric precision and signed scale, clearing all six numeric
modifier declarations for 394/401. 011b35 adds secure runtime gen_random_uuid()
and uuidv4(), with per-row volatile defaults, clearing the fourth UUID table for
395/401. 011b36 adds canonical int4range values, clearing summary_sections for
396/401 and qualifying its unchanged empty COPY through recovery. 011b37 adds
catalog-backed immutable enums, durable type identities, transaction-visible
metadata and typed values. With the dump's two original CREATE TYPE prerequisites
loaded, the table-declaration audit accepts 398/401. This is a prerequisite-aware
audit, not the previous independent empty-catalog audit. The remaining three
tables require pgvector halfvec. 011b38 implements native public.halfvec against
pinned pgvector 0.8.7, including finite values, dimension checks, wire codecs and
recovery. The prerequisite-aware declaration audit now accepts 401/401. Native
halfvec is preprovided; this does not claim CREATE EXTENSION support or full
pgvector functionality. 011b39 qualifies 1,024 combined relations: all 768
captured tables/sequences, 733 ownership/default statements and 6,302 rows from
all 401 original COPY blocks coexist and match PostgreSQL through restart.
See [catalog capacity](../docs/CATALOG-CAPACITY.md). Next are strict full-restore
control statements, extensions/functions/views, indexes, added constraints,
triggers and measured application query/boot gaps. 011b40 now qualifies every
original sequence position and 734 allocations across two restarts alongside the
retained rows. The strict full dump first stops at line 10 on unsupported
`SET statement_timeout = 0`; restore-session semantics are the next measured gate.
See [sequence restoration](../docs/DISCOURSE-SEQUENCE-RESTORE.md).
011b41 adds the actual disabled statement_timeout state, with enabled timers
explicitly rejected. Strict restore now stops at line 11 on lock_timeout; real
configurable lock acquisition must reconcile the existing 30-second guard.
See [disabled timeout scope](../docs/STATEMENT-TIMEOUT.md).
011b42 implements real configurable lock acquisition: default zero disables the
former 30-second guard and positive values produce recoverable 55P03 timeouts.
Settings and real contention match PostgreSQL within the documented integer-input
and database-wide locking scope. Strict dump replay now stops at line 12 on
idle_in_transaction_session_timeout. See [lock timeouts](../docs/LOCK-TIMEOUT.md).
011b43 implements idle transaction expiration with fatal cleanup, actual protocol
readiness boundaries and restart-qualified rollback. Strict dump replay advances
to line 13 on transaction_timeout. Separate transport deadlines and unsupported
numeric forms remain documented. See
[idle transaction timeout](../docs/IDLE-TRANSACTION-TIMEOUT.md).
011b44 qualifies disabled transaction_timeout and records an enabled-timer
cancellation/commit plan backed by eleven PostgreSQL-only lifecycle observations.
Positive deadlines remain unsupported; the COPY reference defers pending timeout
delivery while input is stalled. Strict dump replay now stops at line 14 on
client_encoding. See [transaction timeout contract](../docs/TRANSACTION-TIMEOUT.md).
011b45 exposes UTF-8 client encoding through startup and SQL settings, preserving
PostgreSQL's exact UNICODE alias, transaction scope and byte validation. The
unchanged dump advances to line 16 on set_config with an empty search_path.
See [client encoding](../docs/CLIENT-ENCODING.md).
011b46 adds real standalone set_config calls with literal/parameter arguments,
transaction-local scope, reset semantics and execution-time effects. The dump
still stops at line 16, now on empty search_path rather than a missing function.
The [set_config contract](../docs/SET-CONFIG.md) maps the remaining name-resolution
and prepared-plan gates before empty paths can be accepted.
011b47 qualifies the [empty-path reference contract](../docs/EMPTY-SEARCH-PATH.md):
Describe/Bind reanalyze after path changes, while already-bound portals keep their
resolved targets. Table/sequence/enum lookup, creation errors, regclass display
and transaction scope are observed on PostgreSQL only. No engine or pass credit;
empty-path support remains the next implementation gate.
011b48 implements [regclass resolution context](../docs/REGCLASS-RESOLUTION.md)
through literal binding, runtime casts and wire conversion. Internal Empty context
tests cover qualified names, implicit pg_catalog and identity/quoting behavior.
SQL still rejects empty paths pending relation, enum, sequence and prepared-plan
work; no additional dump progress is claimed.
011b49 applies [relation lookup context](../docs/RELATION-RESOLUTION.md) to reads,
snapshots, write targets and creation namespaces. INSERT/COPY pin their resolved
targets; hidden operations fail before mutation. SQL empty paths remain gated
on enum/sequence expression lookup and prepared reanalysis.
011b50 applies [type and sequence lookup context](../docs/TYPE-SEQUENCE-RESOLUTION.md)
to enum/halfvec parsing, dynamic type validation and sequence expressions/defaults.
Bound identities remain usable, and hidden-name errors precede catalog changes.
Prepared source retention/reanalysis is the next gate before SQL empty paths.
011b51 qualifies [prepared path reanalysis](../docs/PREPARED-PATH-REANALYSIS.md)
and empty SQL search_path. Portals retain old plans; source budgets remain bounded.
The unchanged dump advances to line 17 on check_function_bodies.
011b52 qualifies [check_function_bodies](../docs/CHECK-FUNCTION-BODIES.md)
as real transactional session configuration, with routine creation still rejected.
The unchanged dump advances to line 18 on xmloption.
011b53 qualifies [xmloption](../docs/XMLOPTION.md) session mode, while XML
values remain unsupported. The unchanged dump advances to line 20 on row_security.
011b54 qualifies the [row_security setting](../docs/ROW-SECURITY-SETTING.md),
with policy DDL still rejected. The unchanged dump clears the settings preamble
and stops at line 26 on CREATE SCHEMA discourse_functions.
011b55 qualifies the [schema reference contract](../docs/SCHEMA-CONTRACT.md)
and maps durable catalog, migration, resource and object-lookup requirements.
No schema implementation or Squeal pass credit yet.
011b56 implements [durable namespaces](../docs/DURABLE-NAMESPACES.md): basic
CREATE SCHEMA and pg_namespace identity/name reads, with migration, bounds and
WAL/checkpoint recovery. Non-public objects and broader schema lifecycle remain
unsupported. The unchanged dump reaches the hstore extension at line 33.
011b57 records the [hstore reference contract](../docs/HSTORE-CONTRACT.md),
including extension dependencies, null values, operators and binary send output.
That reference-only slice added no native type or extension implementation.
011b58 implements [native hstore codecs](../docs/HSTORE-CODECS.md) with
bounded values, canonical serialization and live PostgreSQL comparisons.
This was test-compiled groundwork before integration.
011b59 integrates [native hstore](../docs/HSTORE.md) with transactional extension
installation, catalog identities, functions/operators, COPY, wire values and
WAL/checkpoint recovery. The unchanged dump reaches line 40 on COMMENT ON
EXTENSION. Remaining extension operations, namespace lookup and application
boot continue as separate requirements.
Selected-schema/data success is not a complete dump restore.
Application boot remains unqualified.

Work in this order, using a fresh feature branch and a non-fast-forward merge
for each completed slice. Future slices are gates, not promises that all their
requirements fit one implementation branch. Split them further when evidence
requires it, preserving real behavior and independent validation.

1. 007d (complete): infer SELECT parameter types without runtime values.
2. 007e (complete): prepare writes without executing them.
3. 007f (complete): internal implicit transaction ownership through Sync/error/disconnect.
4. 007g (complete): unnamed Parse/Bind/Describe/Execute/Sync with text/binary values.
5. 007h1 (complete): named statements, bound snapshots, portal lifetimes and schema revalidation.
6. 007i (complete): real ActiveRecord initialization and bounded adapter operations. 007i1 session
   settings, 007i2a IN expressions and 007i2b LEFT JOIN are complete;
   007i2c adds OID identifiers, 007i2d name values and 007i2e internal "char" bytes.
   007i2f centralizes executable function identities and records regproc reference
   behavior. 007i2g adds regproc values and real function lookup. 007i2h implements
   type input functions and cstring arguments. 007i2i adds immutable catalog
   relations and passes unchanged adapter initialization/prepared reuse, completing
   007i2. 007i3 qualifies typed table reads, prepared reuse, commit, rollback and
   failed-transaction recovery through the unchanged adapter.
7. 011a: isolated synthetic reference Discourse boot/request capture.
8. 011b: logical import, captured-query replay, then actual read-only Discourse
   requests and recovery checks.

011a is captured: 50 reference HTTP checks passed, with 293 distinct SQL texts.
See docs/DISCOURSE-CAPTURE.md. Next is 011b logical import and query replay.
011b1 inventories the post-request snapshot and records the stylesheet-cache
delta. See docs/DISCOURSE-IMPORT.md for ordered import gates; reference restore
qualification is now complete in 011b2 with an exact logical dump round trip.
See docs/DISCOURSE-RESTORE.md. Engine import and application replay remain open.
011b3 adds genuine smallint/int2 support for a missing captured column type;
see docs/SMALLINT.md. Broader types and schema/import semantics remain open.
011b4 adds bounded/unbounded varchar, assignment versus explicit cast semantics,
and typmod metadata. Slices 011b5 through 011b11 add timestamp, float8, qualified
relation names, atomic text COPY, bytea, unary sign fixes and date. The parallel
011b12/011b13 batch adds inet and json with independent reference and adapter
qualification. JSONB remains separate. Slice 011b14 implements the five measured
array element types, including shape/bounds, codecs, casts and recovery;
docs/ARRAYS.md records its bounds and remaining operator gaps.
docs/ARRAY-IMPORT-PLAN.md records measured array/default/sequence dependencies.
Capture must use an isolated environment and preserve
original SQL, parameters and visibility controls. Captured gaps can change the
SQL implementation queue; they cannot justify fabricated behavior. Visitor
read-only mode does not excuse internal writes from transactional correctness.

007h2 tracks genuine portal suspension separately. The measured ActiveRecord
adapter uses Execute with max_rows zero, so suspension does not block adapter
initialization. Its later-row error timing and snapshot requirements need a
resumable executor, not eager result slicing. The parent 007h remains incomplete
until that separate gate passes. See [adapter evidence](../docs/ACTIVERECORD-NEXT-GATE.md).

The [Discourse demo audit](../docs/DISCOURSE-DEMO.md) defines application-specific
measurement gates. Use actual boot/read query traces to prioritize later SQL and
protocol work rather than treating broad PostgreSQL parity as the demo gate.

| Slice | Work | Dependencies |
| --- | --- | --- |
| [000-regression-runner](specs/000-regression-runner.arf) | Build and validate the pinned upstream regression runner | None |
| [001-wire-session](specs/001-wire-session.arf) | Connect upstream psql to a bounded Rust protocol server | 000-regression-runner |
| [002-first-upstream-pass](specs/002-first-upstream-pass.arf) | Implement the SQL subset required for the first complete upstream test | 001-wire-session |
| [003-transactions](specs/003-transactions.arf) | Implement explicit transactions and catalog changes atomically | 002-first-upstream-pass |
| [004-durable-storage](specs/004-durable-storage.arf) | Persist committed state and recover after process death | 003-transactions |
| [005-sql-and-catalogs](specs/005-sql-and-catalogs.arf) | Expand relational SQL and PostgreSQL catalog compatibility | 003-transactions |
| [005a-select-pagination](specs/005a-select-pagination.arf) | SELECT LIMIT/OFFSET semantics and boundary checks | 004-durable-storage |
| [005b-coalesce](specs/005b-coalesce.arf) | Common-type NULL fallbacks with lazy evaluation | 005a-select-pagination |
| [005c-null-comparison-expressions](specs/005c-null-comparison-expressions.arf) | NULLIF and GREATEST/LEAST with typed comparison semantics | 005b-coalesce |
| [005d-inner-joins](specs/005d-inner-joins.arf) | Explicit INNER JOIN ON with scoped predicates | 005c-null-comparison-expressions |
| [005e-order-by-output](specs/005e-order-by-output.arf) | ORDER BY output aliases and positions | 005d-inner-joins |
| [005f-select-distinct](specs/005f-select-distinct.arf) | Whole-row DISTINCT with bounded execution | 005e-order-by-output |
| [005g-searched-case](specs/005g-searched-case.arf) | Typed searched CASE with lazy execution | 005f-select-distinct |
| [006-isolation-and-concurrency](specs/006-isolation-and-concurrency.arf) | Establish multi-session transaction and locking behavior | 004-durable-storage |
| [007-client-protocol](specs/007-client-protocol.arf) | Support application clients, extended queries and COPY | 005g-searched-case |
| [007a-ruby-client-baseline](specs/007a-ruby-client-baseline.arf) | Measure real pg driver behavior and protocol gaps | 005g-searched-case |
| [007b-select-preparation](specs/007b-select-preparation.arf) | Separate SELECT binding and description from execution | 007a-ruby-client-baseline |
| [007c-typed-parameters](specs/007c-typed-parameters.arf) | Explicitly typed SELECT parameters with separate execution values | 007b-select-preparation |
| [007d-parameter-inference](specs/007d-parameter-inference.arf) | Infer supported SELECT parameter types | 007c-typed-parameters |
| [007e-write-preparation](specs/007e-write-preparation.arf) | Nonexecuting write preparation | 007d-parameter-inference |
| [007f-extended-transactions](specs/007f-extended-transactions.arf) | Extended-cycle transaction ownership | 007e-write-preparation |
| [007g-extended-protocol](specs/007g-extended-protocol.arf) | Bounded extended protocol state machine | 007f-extended-transactions |
| [007h-statement-portals](specs/007h-statement-portals.arf) | Named statement and portal lifetimes | 007g-extended-protocol |
| [007h1-named-statements](specs/007h1-named-statements.arf) | Named retention, bound snapshots and schema revalidation | 007g-extended-protocol |
| [007h2-portal-suspension](specs/007h2-portal-suspension.arf) | Incremental portal execution and suspension | 007h1-named-statements |
| [007i-activerecord](specs/007i-activerecord.arf) | Real ActiveRecord adapter qualification | 007h1-named-statements |
| [007i3-adapter-operations](specs/007i3-adapter-operations.arf) | Actual adapter table reads and transaction recovery | 007i2-type-catalogs |
| [008-compatibility-campaign](specs/008-compatibility-campaign.arf) | Grow and publish reproducible compatibility evidence | 005-sql-and-catalogs, 006-isolation-and-concurrency, 007-client-protocol |
| [009-compatibility-reporting](specs/009-compatibility-reporting.arf) | Separate raw matches from prerequisite-qualified passes | 000-regression-runner, 005c-null-comparison-expressions |
| [010-comments-audit](specs/010-comments-audit.arf) | Verify standalone comments compatibility in fresh databases | 009-compatibility-reporting |
| [011-discourse-read-only](specs/011-discourse-read-only.arf) | Actual Discourse with a small read-only visitor workload | 007i-activerecord, 011b-discourse-replay |
| [011a-discourse-capture](specs/011a-discourse-capture.arf) | Isolated synthetic reference workload capture | 007a-ruby-client-baseline |
| [011b-discourse-replay](specs/011b-discourse-replay.arf) | Logical import, query replay and app validation | 011a-discourse-capture |

Slices 005 onward are direction-setting epics. Break them into concrete, bounded
implementation slices after the first regression pass and transaction work.
Do not attempt broad SQL, MVCC, replication and an optimizer in one change.

The first engine milestone is 002. Persistence arrives in 004; it is not implied
by the earlier SQL milestone. Claim no production readiness from this roadmap.

011b21 adds post-creation SET/DROP DEFAULT using the existing literal and sequence
default machinery, with transactional metadata and recovery. See
[ALTER defaults](../docs/ALTER-DEFAULTS.md). Explicit regclass syntax, sequence
ownership, remaining constraints, faithful full schema import and actual application
boot are still gates. Client/adapter qualification is not a running Discourse forum.


011b22 implements post-creation sequence ownership and lifecycle deletion, with
separate default references, atomic dependency preflight and durable metadata.
See [sequence ownership](../docs/SEQUENCE-OWNERSHIP.md). Next, establish durable
relation OIDs and catalog-aware regclass before accepting the dump's explicit
casts; [the plan](../docs/REGCLASS-PLAN.md) records the needed boundaries. The
retained dump has 367 ownership declarations and 366 regclass defaults, including
plugin schema. Full import and actual Discourse boot remain unqualified.


011b23 establishes real durable relation OIDs, separate from sequence value IDs,
with non-reuse across abort/drop/restart, legacy migration and bounded snapshots.
See [relation identities](../docs/RELATION-IDENTITIES.md). Next is catalog-aware
regclass binding, codecs and sequence integration; a registry alone is not SQL
introspection or a completed application import.

011b24 adds bounded [regclass](../docs/REGCLASS.md): explicit catalog-aware casts,
stored identities, text/binary codecs, prepared contexts and the dump's literal
sequence/default forms. General dependency-bearing regclass defaults and automatic
replanning remain explicit limits. Next are the remaining schema constraints and
original dump replay, followed by catalog/query gaps measured from real requests.

011b25 implements the retained plugin-bearing dump's named NOT NULL syntax,
preserving names rather than stripping CONSTRAINT clauses. The audit found 42
declarations across 21 tables. See [named NOT NULL](../docs/NAMED-NOT-NULL.md).
The next default gate is CURRENT_TIMESTAMP (14
defaults across 13 tables), requiring transaction-time semantics. Primary keys,
foreign keys, CHECK, indexes and plugin extension/function/trigger objects remain
larger import gates. These measurements do not establish a minimal core fixture
or qualify the original dump as restored into Squeal.

011b26 adds internal [transaction clock context](../docs/TRANSACTION-CLOCK.md),
without exposing SQL clock functions or timestamptz. The live reference audit
separates message time, transaction time, lock waits and prepared/COPY lifecycles.
Next is real timestamptz and timezone-sensitive conversion, then current-time
expressions/defaults. See [the ordered plan](../docs/CURRENT-TIMESTAMP-PLAN.md).

011b27 completes bounded [timestamptz](../docs/TIMESTAMPTZ.md), including actual
UTC/Los Angeles conversion, distinct Parse/Bind/Execute settings, strict mixed
comparisons and durable values. CURRENT_TIMESTAMP/now() expressions and defaults
are the next engine gate. Remaining constraints/catalog behavior and faithful
core import/replay still precede an actual Discourse boot qualification.

012 records a separate [PostgreSQL speed baseline](../docs/POSTGRES-BENCHMARK.md).
Identical supported read/write workloads show PostgreSQL ahead on latency and
Squeal using less resident memory. This measurement changes neither compatibility
coverage nor the correctness-first Discourse milestone.

013 completes a measured [read performance pass](../docs/READ-PERFORMANCE.md):
single-table scans borrow source rows instead of copying them twice. Existing
budgets, errors, snapshots and ordering remain intact. Balanced baseline/candidate
runs improve median reads by 1.4x to 3.6x across the measured workloads. Incremental
durable writes and further executor optimization remain separate work; the next
functional gate is still CURRENT_TIMESTAMP/now() defaults.

014 completes a measured [write execution pass](../docs/WRITE-PERFORMANCE.md):
catalog snapshots share immutable rows, and INSERT budget checks use exact
per-table payload counts. Time outside COMMIT improved 1.3x to 2.1x, with a
1.11x full-batch improvement at the smaller size. Large-catalog overall timings
were too variable to claim a speedup. Existing full-catalog WAL and recovery
contracts remain unchanged. Incremental WAL is still a separate design task.

015 completes [incremental WAL](../docs/INCREMENTAL-WAL.md): versioned delta
records log metadata and row changes with exact predecessor checks. Full
checkpoints, validation and sync-before-acknowledgement remain intact. Legacy
snapshots are still readable. The measured WAL-only workload writes 99.85% fewer
bytes; checkpoint-enabled batch medians improve 1.32x and 3.02x. Full validation,
changed-table scans and full checkpoints remain costs. This adds no SQL coverage;
clock defaults are still the next Discourse import/replay gate.

016 completes [commit validation and size reuse](../docs/COMMIT-VALIDATION-PERFORMANCE.md).
Immutable row proofs require exact schema matches; appends invalidate them and
deserialization never restores them. Encoded size reuses only an unchanged
prefix, preserving full-checkpoint limits. At 10k background rows the paired
batch median falls 38%, to 1.55x PostgreSQL, with unchanged sync/checkpoints.
Changed-table copying/scans and full checkpoints remain costs. Clock defaults
remain the next functional Discourse gate.

017 completes [COMMIT phase measurement](../docs/COMMIT-PHASE-PROFILE.md).
Normal and instrumented builds separate ordinary commits from full checkpoints,
with PostgreSQL controls and recovered data. WAL sync accounts for about 89%
of the instrumented ordinary window; validation averages about 12 microseconds.
Next performance work should measure WAL sync strategy and file growth under
unchanged acknowledgement guarantees, with checkpoint policy treated separately.
No optimization or SQL coverage is claimed; clock defaults remain next for
faithful Discourse import/replay.

018 completes the [WAL sync investigation](../docs/WAL-SYNC-INVESTIGATION.md).
The sync_data-only candidate has no consistent engine benefit and is removed.
Initialized WAL space is substantially faster in filesystem probes; adopting it
requires a versioned logical-end/generation design, recovery/corruption handling,
rollover and allocation-failure tests. No storage behavior changes in this slice.
Clock defaults remain the next functional Discourse gate.

019 completes [preallocated WAL](../docs/PREALLOCATED-WAL.md). New stores track
a checked logical end and sequence bounds inside initialized capacity. Legacy
stores remain readable without conversion; checkpoint reset preserves capacity.
Paired 10k COMMIT/full-batch medians fall 48%/28%; a complete measured allocation
lifecycle improves 14%. Capacity high-water retention and fail-closed damaged
boundary recovery are explicit limits. Automatic migration, torn-boundary repair
and background checkpointing remain separate work. Clock defaults still precede
faithful Discourse import/replay.
