# Implementation status

Updated 2026-12-29 UTC.

[Full PostgreSQL 18.7 schedule](../evidence/milestones/310-upstream-century.json)
at 47b4733 qualified **101/235**. All 76 passes from the
[previous milestone](../evidence/milestones/216-upstream-relations.json) held.
Both engines passed the 81 standalone scripts. Squeal also passed setup
and 19 scripts that rely on it. See [reproduction steps](COMPATIBILITY-REPORTING.md).

The new passes cover operators, covering indexes, roles, locks,
[replica identity](REPLICA-CONSTRAINTS.md), catalog views, network types,
floating-point math and [partitions](PARTITION-TREE.md).
[Database DDL](DATABASE-OWNERS.md) tracks catalog entries separately from
connectable startup databases. [XML mapping](XML-MAPPING.md) matches the
pinned build without libxml. [Time zone views](TIMEZONE-VIEWS.md) use the
pinned PostgreSQL time zone data.

The previous 16 gains cover geometry, tuple identifiers, role attributes and passwords,
catalog checks, prepared statements, transaction IDs, hash partitions,
numeric expressions and parallel writes. See [spatial indexes](REGION-SPGIST.md),
[tuple ranges](TID-RANGES.md), [parallel writes](PARALLEL-WRITES.md) and
[catalog capacity](CATALOG-CAPACITY.md) for implementation limits.

The [56-pass milestone](../evidence/milestones/152-upstream-hash-types.json)
added hash indexes, scalar types, advisory locks and operator links.
The next four passes cover schema creation, user casts, real arithmetic
and enum behavior. See [schema elements](SCHEMA-ELEMENTS.md),
[casts](CREATE-CAST.md), [real arithmetic](FLOAT4-ARITHMETIC.md) and
[enum domains](ENUM-DOMAINS.md) for scope and limits.

Slices 118 through 123 add [scan preferences](PLANNER-SETTINGS.md),
[row comparisons](ROW-COMPARISONS.md), the [constraint catalog](CONSTRAINT-CATALOG.md),
[partition lookups](PARTITION-LOOKUP.md) and [built-in signatures](BUILTIN-SIGNATURES.md).

Slices 112 through 117 add [ordered enum additions](ENUM-ADD-VALUE.md),
[correlated scalar projections](CORRELATED-SCALARS.md),
[explicit B-tree operator classes](INDEX-OPCLASSES.md),
[generated expression formatting](PRETTY-EXPRESSIONS.md) and
[grouped table drops](DROP-TABLES.md).

Slices 106 through 111 add [identity and generated columns](IDENTITY-GENERATED.md),
[regtype and enum operations](REGTYPE-ENUMS.md), [table scans and EXPLAIN](TABLE-PLANS.md),
[relation visibility](RELATION-VISIBILITY.md) and [catalog details](RELATION-DETAILS.md).
See [regression gaps](REGRESSION-GAPS.md) for the remaining differences.

011b175 and 011b176 add [UTF-8 words, hyphenation and punctuation](SEARCH-VECTOR.md).
Chromium finds a newly posted Café-style compound after indexing.

011b172 through 011b174 add [multi-word and quoted search](DISCOURSE-PHRASES.md).
The signed-in probe distinguishes an unordered match from an exact
phrase and opens the matching reply.

011b168 through 011b171 add [grouped topic search](TOPIC-RANKING.md).
The signed-in topic endpoint ranks two garden topics and returns the
new reply when searching its body for shade.

011b163 through 011b167 add [text search predicates and ranking](QUERY-MATCH.md).
Prefix and weight filters work for flat conjunctions. Cover density
ranking now supports multiple terms.

011b158 through 011b162 verify [signed-in tags and indexing](DISCOURSE-REPLY.md#signed-in-tags-and-indexing).
The browser sees the basil tag. The member and reply search rows survive
restart.

011b157 verifies [live index discovery](INDEX-CATALOG.md#live-index-definitions).
All 1,283 public index definitions and ordered column arrays in the
synthetic restore matched PostgreSQL 18.7. ActiveRecord read four user
email indexes and the browser reply passed without a schema cache dump.

011b152 through 011b156 add [reading state](DISCOURSE-REPLY.md#reading-state).
The browser now requires successful private message tracking and reading
time updates. [UPDATE FROM](UPDATE.md) and [INSERT SELECT](INSERT-SELECT-SOURCE.md)
support the joined receipt queries.

011b151 verifies [password login and a browser reply](DISCOURSE-REPLY.md).
The third post on topic 10 survived reload and database restart. The probe
runs with plugins off.

011b148 through 011b150 add [UPDATE and DELETE](ROW-MUTATIONS.md).
Both WAL layouts matched 99 PostgreSQL observations each. A disposable
copy of the Discourse restore passed direct SQL edits and deletion with
rollback and restart.

011b143 through 011b147 [browser navigation](BROWSER-TOPICS.md)
verify the latest HTML page and all three listed topics through Chromium.
This work follows release 20261227. It covers development asset writes,
parenthesized UNION inputs and theme ordering. Original dependency locks,
plugins and a fully read-only database remain open.

011b133 through 011b135 [tag visibility](TAG-VISIBILITY.md) add
uncorrelated IN and NOT IN subqueries and derived tables. The full query
matched 41 observations per WAL layout. The development Rack request for
GET /latest.json returned HTTP 200 with topic IDs 5, 10 and 8.
011b136 [COUNT](COUNT.md) handles the filtered post count for /t/5.json.
011b137 [integer MAX](INTEGER-MAX.md) returns the last visible post number.
011b138 [post ages](INTERVAL-EPOCH.md) and 011b139
[random ordering](RANDOM-ORDER.md) let the request reach the recursive
subcategory lookup.

011b140 through 011b142 add [recursive traversal](RECURSIVE-CTE.md),
[NULL-safe comparisons](DISTINCT-FROM.md) and [integer MIN](TOPIC-LINKS.md).
On the restored development forum, all three listed topics returned HTTP 200
with the expected five posts.

011b128 through 011b132 [tag counts](TAG-COUNTS.md) cover UNION,
UNION ALL, GROUP BY and integer SUM. Populated tag queries matched
PostgreSQL in 80 observations per WAL layout.

011b124 through 011b127 [primary key discovery](INDEX-CATALOG.md)
verified 379 primary keys and 22 tables without one. A development
Discourse instance initialized against Squeal with updated dependencies
and plugins disabled.

011b118 through 011b123 [column discovery](COLUMN-CATALOGS.md) let
ActiveRecord read 3,716 columns across 401 restored tables. The adapter
maps embeddings to String.

011b115 through 011b117 [type discovery](TYPE-DISCOVERY.md) cover
all 38 named types, two catalog vectors and five information_schema domains.
The pinned reference verifies 107 type records. Discovery with live type IDs
finds 55 of 58 element names. Arrays of hstore and restored enums and the
wider input routine inventory remain open. Four strict comparisons differ.

011b114 [type discovery](TYPE-DISCOVERY.md) verifies 64 built-in types and their input routines against PostgreSQL. All six ranges are present. Four captured inventories still differ.

011b113 [boot connection replay](DISCOURSE-BOOT-REPLAY.md) verifies all
401 live table counts after restart. ActiveRecord can discover and read
restored tables. All 25 queries from the first connection execute and 21
match the captured rows and command tags. Four type discovery queries
still differ. Actual Discourse boot remains open.

011b112 [integer foreign keys](FOREIGN-KEYS.md) completes the unchanged
Discourse dump restore. All 401 COPY counts matched the input, totaling
6,302 rows. The engine created 379 primary keys, [904 explicit indexes](INDEX-REPLAY.md),
[five triggers](TRIGGER-ATTACHMENTS.md) and 32 foreign keys. A profile
query returned identical results after a process restart.

011b111 added BEFORE row triggers on INSERT and COPY. That replay reached
the first foreign key on line 38380.

011b108 through 011b110 cover [integer COALESCE keys](COALESCE-UNIQUE-KEYS.md),
[character counts](CHAR-LENGTH-PREDICATE.md) and [LIKE predicates](TEXT-LIKE.md).
Earlier runs reached 578 indexes with 011b104 and 011b105
[JSONB extraction](JSONB-FIELD-TEXT.md) and [expression keys](EXPRESSION-BTREE-KEYS.md),
then 718 with 011b106 and 011b107 [left](TEXT-LEFT.md) and
[text prefix keys](LEFT-BTREE-KEYS.md).

011b102 [daily unique keys](DATE-UNIQUE-KEYS.md) and 011b103
[ordinary lower keys](LOWER-ORDINARY-KEYS.md) reached 537 indexes
before the JSONB expression index on line 35775.

011b101 [unique md5 keys](MD5-UNIQUE-KEYS.md) support composite media
indexes. Replay created 361 of 904 explicit indexes and reached the
timestamp-to-date cast on line 34543.

011b100 [timestamp BRIN](BRIN-TIMESTAMPS.md) maintains minmax summaries
and NULL flags over native row ranges. That replay created 310
indexes and stopped on the unique `md5((url)::text)` key at line 34186.

011b99 [floating-point keys](FLOAT-BTREE-KEYS.md) support real and double
precision columns. That replay created 269 indexes and stopped on line
33899 at the BRIN index on `browser_pageview_events.created_at`.

011b98 [date keys](DATE-BTREE-KEYS.md) and 011b97 [text casts in
predicates](INDEX-PREDICATE-TEXT.md) are integrated with unique lower
keys. The combined replay created 137 indexes before reaching the double
precision score in `idx_reviewables_score_desc_created_at_desc` at line
32975. The next replay passed the text-cast predicates.

011b96 [unique lower keys](LOWER-UNIQUE-KEYS.md) enforce C-locale
uniqueness. That replay created 116 indexes and stopped on a date
key at line 32828.

011b95 [partial unique indexes](PARTIAL-UNIQUE-INDEXES.md) checks only
rows where the predicate is true. That replay created 66 indexes
and stopped on `lower((name)::text)` at line 32478.

011b94 [btree INCLUDE](BTREE-INCLUDE.md) retains typed non-key values
through writes and recovery. That replay created 59 indexes and
stopped on a partial unique index at line 32429.

011b92 and 011b93 record PostgreSQL reference behavior for
[trigger attachments](TRIGGER-ATTACHMENT-CONTRACT.md) and
[foreign keys](FOREIGN-KEY-CONTRACT.md). Native write coverage is recorded above.

011b91 [tsvector GIN indexes](GIN-TSVECTOR.md) maintains canonical lexeme
postings. Planner support remains open.

011b90 [btree key ordering](BTREE-KEY-ORDER.md) supports ASC, DESC and
per-column NULL placement in ordinary and partial indexes. That replay
created 30 indexes and stopped at INCLUDE on line 32226.

011b89 [ordinary partial btree indexes](PARTIAL-BTREE-INDEXES.md) filters
row positions through bounded immutable predicates. That replay created
29 indexes and stopped on descending keys at line 32219.

011b88 [integer array GIN indexes](GIN-ARRAY-INDEXES.md) stores postings
for single integer[] and bigint[] columns. That replay created 12 indexes
and stopped at a partial btree index on line 32100.

011b87 [ordinary btree indexes](BTREE-INDEXES.md) maintains ordered row
positions for integer and boolean keys through INSERT, COPY and restart.
That replay created ten indexes and stopped at the first GIN index on
line 32086. Planner index scans and full restore remain open.

011b86 [unique indexes](UNIQUE-INDEXES.md) is complete for bounded btree
column keys. That replay created three unique indexes and stopped at
`CREATE INDEX by_link` on line 32037. Full restore remains unqualified.

011b85 [primary keys](PRIMARY-KEYS.md) is complete within its bounded scope.
Native named/generated keys enforce uniqueness and NOT NULL across INSERT,
prepared writes and COPY, including recovery. Focused checks include 103 live SQL
comparisons, COPY/extended-protocol cases and 50 publication-fault subscenarios.
At that milestone the unchanged dump passed the primary-key section and stopped at
CREATE UNIQUE INDEX on line 32016. Full restore and Discourse HTTP remain unqualified.

011b84 [durable views](DURABLE-VIEWS.md) is complete within its bounded scope. Definition DDL, comments,
identity reservations and rollback pass focused native/reference tests. An
unchanged replay at that milestone creates 401 tables, 367 sequences and the view, imports 6,302
rows, then fails on ADD CONSTRAINT PRIMARY KEY at line 28985. Neither full restore
nor actual Discourse requests are qualified. Plain views now have
native reads and dependency snapshots: the captured view matches through prepared
reads and restart, with Bind-time snapshot/result-shape checks. Nested plain views
also retain transitive snapshots and freeze wildcard columns across replacement.
Limited/offset nonvolatile views now preserve early stopping, sorting boundaries
and unused-output pruning. Boundary probes match successful rows and SQLSTATEs;
partial rows before errors now match the qualified simple/prepared conversations.
Unlimited ordered and DISTINCT views now preserve safe filter pushdown, including
prepared predicates, and retain outputs needed for duplicate elimination.
Unsorted supported volatile expressions retain per-row values and unused output
evaluation; safe filters cannot cross a referenced volatile output. Sorted outputs
defer volatile evaluation until demanded unless needed for sorting or DISTINCT.
Safe AND conjuncts move independently through nested views. Joined-view snapshot
collection now deduplicates transitive dependencies and validates source namespaces;
Plain inner joins now expand view projections and predicates, preserving output
scope through nested join trees. LEFT JOIN keeps computed nullable outputs behind
a projection boundary, prunes unused outputs, and propagates stopping demand.
Safe filter pushdown avoids evaluating discarded input rows; nullable-side
pushdown retains the outer filter. Joined nonvolatile sorting, DISTINCT,
LIMIT/OFFSET and source-free views now retain their execution boundaries.
Same-typed column equality INNER joins in the view scan path build a bounded
ordered lookup before producing matches. Resumable view cursors now retain
unsorted volatile values across join rescans and continue only when more rows
are demanded. Joined sorted/DISTINCT volatile view bodies and direct volatile
table functions now pass focused comparisons. General nextval expressions remain
unsupported. Partial rows before errors now reach clients without a completion
tag, preserving transaction recovery and pre-error output settings. Binary output
and discard-until-Sync checks pass; results remain buffered until execution ends.
Focused view crash recovery passes both WAL layouts with checkpoints and WAL-only
replay; ten malformed-definition cases refuse startup. Lint and 357 Rust/22 Python
tests pass. View publication also passes 75 crash/I/O scenarios across both WAL
layouts, with atomic definition/comment/base-row recovery and no premature success.

011b83 qualifies [stored view query bindings](VIEW-QUERY-BINDINGS.md), initially
compiled for kernel tests. The captured SELECT matches live reference rows and
names after query serialization. Identity, wildcard, ordering, timezone and
malformed metadata tests cover the representation. CREATE VIEW, catalog/WAL
integration, nested expansion and application qualification remain unfinished.
Lint, 337 Rust/22 Python tests, 135 specs, the explicit captured-query kernel
test and the full SQL differential suite pass. See the slice evidence for scope.

011b82 adds [wider bounded join sources](WIDE-JOIN-SOURCES.md). The captured
badge_posts SELECT matches PostgreSQL's 50 output columns and three retained
posts, including after native restart. Column-origin metadata is excluded
explicitly. Lint, 330 Rust/22 Python tests, 134 specs, 29 exact conversations,
boundary/prepared cases and the SQL regression suite pass. The unchanged full
dump still fails at CREATE VIEW line 2131; durable views and app boot remain.

011b81 adds [ARRAY constructors](ARRAY-CONSTRUCTORS.md). Lint, 329 Rust/22 Python
tests, 133 specs, 35 exact constructor conversations, ten SQLSTATE checks,
eight prepared conversations and native capacity/depth checks pass. Existing
ANY/ALL and full SQL regression suites pass. An extracted unchanged view SELECT
probe finds the next native read blocker: join column limit exceeded (54000).
Full dump still requires CREATE VIEW; neither full restore nor app boot passes.

011b80 adds [scalar-array comparisons](SCALAR-ARRAY-COMPARISONS.md): ANY, SOME
and ALL use the normal comparison binder over concrete array elements. The
focused qualification passes 893 exact conversations, two SQLSTATE checks
and four prepared-protocol comparisons, including binary array input. ARRAY
constructors and native views remain unfinished.
Lint, 329 Rust/22 Python tests, 132 specs and the 2,074-statement SQL
differential suite with associated scripts also pass.

011b79 adds grouped join trees and implicit table aliases. Lint, 329 Rust tests,
22 Python tests, 18 exact live conversations, six SQLSTATE comparisons and
prepared reads pass. Complete source-tree depth and parenthesis nesting are
bounded separately. The 2,074-statement SQL differential suite and associated
scripts pass. Views and ARRAY/ANY expressions remain unfinished.

011b78 records the [view contract](VIEW-CONTRACT.md): 67 pinned PostgreSQL SQL
observations, a prepared-result change check, and the unchanged captured view
reading real rows. This is reference-only evidence. Native views remain the
strict restore blocker at line 2131; the implementation sequence is documented.

011b77 adds [table and column comments](RELATION-COMMENTS.md), with real
pg_description rows, transactional lifecycle and durable identity cleanup.
Lint, 329 Rust/22 Python tests, 143 storage tests, 33 exact live conversations
and three SQLSTATE comparisons pass. Unchanged restore creates 50 tables and
applies 11 comments before stopping at CREATE VIEW public.badge_posts, line
2131. Full restore/application qualification remains unfinished.

011b76 adds [default storage settings](DEFAULT-STORAGE-SETTINGS.md). Unchanged
restore passes both settings and creates 49 tables, 40 sequences and all eight
functions before reaching COMMENT ON TABLE public.posts at line 1968. Lint,
325 Rust/22 Python tests, 54 exact setting conversations, focused two-table
recovery and shared settings-protocol regressions pass. No alternate storage
backend or full restore/application qualification is claimed.

011b75 integrates [durable trigger functions](TRIGGER-FUNCTIONS.md). The unchanged
dump now creates all eight functions and stops on default_tablespace at line 216.
Creation, replacement, drop, rollback-safe identities and deferred validation are
real; trigger attachment and writer execution remain unfinished. Native body
compilation follows the 011b72 reference audit, 011b73 dollar-string lexer and
011b74 interpreter qualification. Function lifecycle and final ActiveRecord
comparisons pass. Complete schema restore and actual Discourse boot/request
replay are still unqualified; the last upstream whole-file result remains 2/235.

011b71 previously integrated actual vector/halfvec extension ownership and
recovery, moving strict restore beyond vector to the first function declaration.
The entries below record their historical slice results.

011b70 makes halfvec descriptors identity-bearing while preserving frozen legacy
recovery. Lint, 299 Rust/22 Python tests, 137 storage tests, 2,074 SQL comparisons,
client protocols, live halfvec probes and ActiveRecord pass. Only legacy OID 8000
is registered so far; new writes use explicit descriptors that older binaries
cannot decode. Dynamic catalog ownership/installation remains next, with strict
restore still at vector line 75. See [halfvec identities](HALFVEC-IDENTITIES.md).


011b69 captures four immutable pre-migration halfvec stores from 3c01f4c.
Recovery qualifies both WAL layouts/checkpoint modes, old OIDs 8000/8001, typed
defaults, exact signed-zero wire values, rollback and another restart after new
writes. One real recovery test covers all four stores; lint, 121 specs and 22
Python tests pass. Engine behavior is unchanged. The fixtures now guard the
next catalog-owned type identity implementation.


011b68 qualifies [native dense-vector primitives](VECTOR-PRIMITIVES.md) against
430 text cases, 1,024 binary cases and 203 ordering pairs from pinned pgvector.
Lint, 297 Rust and 22 Python tests pass. Values preserve exact finite binary32
words and signed underflow, with bounded decoding and serialization validation.
The module remains test-only until catalog-owned type and extension integration;
strict restore remains at vector line 75.


011b67 qualifies the pinned [pgvector extension contract](VECTOR-EXTENSION-CONTRACT.md)
with 113 SQL observations and 22 binary cases. These are reference-only results.
Pre-existing halfvec conflicts, extension-owned arrays, rollback and signed
underflow semantics shape the next implementation. Bootstrap halfvec identities
need explicit legacy recovery before new catalog-owned types; no engine
compatibility or full-restore credit is added.


011b66 integrates native unaccent(text), with real extension/function identities,
comments, rollback and recovery. 2,811 SQL and 16 wire comparisons pass, along
with lint, 296 Rust/22 Python tests, 135 storage tests and the full SQL/client/
ActiveRecord regression suites. Unchanged strict restore passes unaccent and
stops at vector line 75. Dictionary APIs and general extension lifecycle remain
unsupported; actual Discourse boot/request replay remain unqualified. See
[unaccent](UNACCENT.md).


011b65 qualifies native default unaccent transformation with 3,075 exact live
PostgreSQL comparisons, including all 2,661 pinned rules. Lint, 294 Rust and
22 Python tests pass. The primitive is test-only pending durable extension and
SQL binding integration; strict restore remains at unaccent line 61. See
[unaccent scope](UNACCENT.md).


Latest engine slice: [011b64 native pg_trgm](PG-TRGM.md) installs durable
extension/function identities and executes show_trgm, similarity and
similarity_dist with real SQL types. Catalog comments, search-path lookup,
fresh SELECT resolution and stale retained INSERT rejection are qualified.
All 144 focused SQL cases, eight wire cases, 292 Rust/22 Python tests, 133 storage
tests and SQL/client/ActiveRecord regressions pass. Existing hstore/comment
probes also pass. The unchanged dump now reaches unaccent at line 61; full
restore and actual Discourse boot remain unqualified.

Previous engine slice: [011b63 real/float4](FLOAT4.md) adds OID 700, binary32
storage and wire values, casts, PostgreSQL rendering and catalog identity.
Qualification passes 64 SQL comparisons, 47 wire cases, 10,632 formatter
samples, 290 Rust/22 Python tests, 131 storage tests and all SQL/client/ActiveRecord
regressions. The milestone records the final formatter safety change and test
boundary. Strict restore still stops at pg_trgm on line 47; extension integration
and actual Discourse boot remain unqualified.

Latest primitive slice: [011b62 native trigrams](TRIGRAM-PRIMITIVES.md) matches
420 extraction arrays and exact float4 similarity/distance bits for 308 pairs
against live PostgreSQL. All 288 Rust/22 Python tests and lint pass. The module
is test-compiled pending actual SQL integration; it does not enable pg_trgm
installation. SQL float4 support and durable extension dispatch remain next.

Latest reference slice: [011b61 pg_trgm contract](PG-TRGM-CONTRACT.md) records
239 PostgreSQL-only observations for extraction, float4 similarity, directional
word similarity, settings, catalog lifecycle and index dependencies. It adds no
Squeal compatibility credit. Native trigram execution and installation are next.

Previous engine slice: [011b60 extension comments](EXTENSION-COMMENTS.md) implements
transactional replacement/removal and real pg_description rows. Legacy loading,
valid-checksum corruption rejection and WAL/checkpoint recovery are qualified.
The unchanged Discourse dump passes the hstore comment and stops at line 47 on
CREATE EXTENSION pg_trgm. Full restore and actual Discourse boot remain unqualified.
All 285 Rust/22 Python tests, 129 storage tests, 2,074 SQL comparisons and
wire/transaction/ActiveRecord checks pass. The recorded full upstream score
remains 2/235; that schedule was not rerun for this slice.

Previous engine slice: [011b59 native hstore integration](HSTORE.md) implements
transactional installation, real type/function identities and catalog rows,
casts, functions/operators, COPY, typed wire values and durable recovery.
The unchanged dump passes CREATE EXTENSION and stops at line 40 on COMMENT ON
EXTENSION. Full dump restore and actual Discourse boot remain unqualified.

Qualification includes 284 Rust/22 Python tests, 128 storage tests, 2,074 SQL
comparisons and wire/transaction/ActiveRecord checks. Focused hstore probes
separately exercise SQL, ordering, prepared identity lifetimes and two recovery
modes. The final table-name collision guard received focused and unit checks
after the broad suite began; the milestone records that qualification boundary.

Earlier slices qualified [the reference contract](HSTORE-CONTRACT.md),
[native codecs](HSTORE-CODECS.md) and [durable namespaces](DURABLE-NAMESPACES.md).
Non-public object lookup and broader schema/extension lifecycle remain gaps.

Previous engine slice: [011b54 row_security](ROW-SECURITY-SETTING.md) stores the
boolean setting with transactional/reset semantics while rejecting policy DDL.
Its 99 focused comparisons and six policy rejection checks pass; a separate
PostgreSQL restricted-role probe confirms off raises an error rather than bypassing
policies. All 2,074 SQL comparisons and wire/transaction/ActiveRecord checks pass. The unchanged dump clears the settings
preamble and stops at line 26 on CREATE SCHEMA discourse_functions.

Previous engine slice: [011b53 xmloption](XMLOPTION.md) stores content/document mode
with canonical reporting and transactional/reset behavior. Its 59 focused
comparisons and two unsupported-XML checks pass, as do 271 Rust/22 Python tests.
All 2,074 SQL comparisons and wire/transaction/ActiveRecord checks pass. The unchanged dump advances to line 20
on row_security; XML values, full restore and actual Discourse boot remain
unsupported or unqualified.

Previous engine slice: [011b52 check_function_bodies](CHECK-FUNCTION-BODIES.md)
adds actual boolean session storage, canonical reporting and transaction/reset
semantics. The 93 focused comparisons and two unsupported-routine checks pass,
as do all 271 Rust/22 Python tests. All 2,074 SQL comparisons and wire/transaction/ActiveRecord checks pass.
The unchanged dump advances to line 18 on xmloption. User-defined routines,
full restore and actual Discourse boot remain unsupported or unqualified.

Previous engine slice: [011b51 prepared path reanalysis](PREPARED-PATH-REANALYSIS.md)
retains SQL source, fixed parameter contracts and immutable portal plans. Empty
paths now reach real SQL/protocol tests: 96 successful comparisons and 25 error
checks pass with explicit metadata exclusions. Two resource tests pass; all 271
Rust and 22 Python unit tests pass. All 2,074 SQL comparisons and wire/transaction/ActiveRecord regressions pass.
The unchanged dump advances to line 17 on check_function_bodies. Full restore
and Discourse boot remain unqualified.

Previous engine slice: [011b50 type and sequence resolution](TYPE-SEQUENCE-RESOLUTION.md)
threads the lookup path through enum/halfvec parsing, dynamic type validation,
sequence calls and defaults. Hidden names fail before mutation; existing bound
identities remain usable. Five new engine/codec tests pass. SQL empty search_path
remains gated on prepared source retention/reanalysis. Full dump restore and the
Discourse demo remain unqualified. Qualification passes 269 Rust/22 Python tests,
102 specs, 2,074 SQL comparisons and all wire/transaction/ActiveRecord checks.
The unchanged dump still stops at line 16 with explicit 0A000.

Previous engine slice: [011b49 relation resolution context](RELATION-RESOLUTION.md)
uses the supplied path for reads, snapshots, write targets and creation namespaces.
Unqualified CREATE has its distinct missing-schema error; rejected hidden targets
leave catalog/rows intact. INSERT/COPY retain resolved targets across context
changes. Four new real catalog/plan tests pass. SQL empty search_path remains
gated on enum/sequence expressions and prepared reanalysis. The Discourse demo
and full dump restore remain unqualified. Qualification passes 264 Rust/22 Python
tests, 101 specs, 2,074 SQL comparisons and all wire/transaction/ActiveRecord
checks. The unchanged dump still stops at line 16 with explicit 0A000.

Previous engine slice: [011b48 regclass resolution context](REGCLASS-RESOLUTION.md)
threads an explicit path through literal binding, runtime casts and wire
conversion. Four new engine/codec tests exercise internal Empty context,
qualification/quoting, numeric identities and context preservation without
changing shared catalog state. SQL still rejects empty search_path. Ordinary
relation targets, enum/sequence lookup and prepared reanalysis remain gates.
260 Rust/22 Python tests, 100 specs, 2,074 SQL comparisons and all wire,
transaction and ActiveRecord checks pass. Strict dump replay still stops at line 16.

Latest investigation: [011b47 empty search path](EMPTY-SEARCH-PATH.md) qualifies
54 reference query cases and 28 protocol phases on PostgreSQL only. Describe
and Bind reanalyze after path changes; already-bound portals retain resolved
targets. The implementation plan covers namespace lookup, casts, enum parsing,
prepared source retention and portal resource bounds. No engine change or Squeal
pass credit. Empty search_path and full dump restore remain blocked.

Previous engine slice: [011b46 set_config](SET-CONFIG.md) implements bounded standalone
calls with literal/parameter arguments and real transactional settings effects.
51 simple-query and 27 extended comparisons pass, including local scope through
Sync, parameter inference, resets, rollback and connection isolation. Five error
checks separately qualify SQLSTATE/message/recovery; runtime SELECT errors still
omit PostgreSQL's preceding row description. General expressions and multiple
statements per simple Query remain unsupported. The unchanged dump still stops
at line 16, now explicitly on empty search_path. Name resolution and prepared-plan
behavior must be qualified before accepting it. Full restore and application boot
remain open. Qualification passes 256 Rust/22 Python tests, 98 specs, 2,074
SQL comparisons and all wire/transaction/ActiveRecord checks.

Previous slice: [011b45 UTF-8 client encoding](CLIENT-ENCODING.md) supports startup
and SQL aliases with transactional reporting, including PostgreSQL's exact
UNICODE exception. 63 settings/protocol comparisons and seven startup aliases
pass, along with Unicode query/parameter/COPY round trips and malformed input
rejection. Other encodings remain unsupported. The unchanged dump advances to
line 16 on set_config with an empty search_path. Qualification passes 256 Rust/22
Python tests, 2,074 SQL comparisons and all wire/transaction/ActiveRecord checks.
Full restore and actual Discourse boot remain open.


Previous slice: [011b44 transaction timeout contract](TRANSACTION-TIMEOUT.md)
qualifies the actual disabled state through settings. Positive deadlines remain
explicitly unsupported. 71 settings/protocol comparisons pass, while 11 separate
PostgreSQL-only cases establish the enabled lifecycle and delayed COPY interrupt
boundary with no Squeal pass credit. The plan covers active cancellation, setting
changes, abort and the durable commit boundary. The unchanged dump now stops at
line 14 on client_encoding. Qualification passes 255 Rust/22 Python tests, 2,074 SQL
comparisons and all wire/transaction/ActiveRecord checks. Full restore and actual
Discourse boot remain open.

Previous slice: [011b43 idle transaction timeout](IDLE-TRANSACTION-TIMEOUT.md)
implements actual session expiration at ReadyForQuery/command-read boundaries.
Positive settings send FATAL 25P03, drop private work and close the connection;
zero disables this timer. Eight setting comparisons and 13 connection scenarios
per engine match PostgreSQL, including partial frames, aborted transactions,
extended gaps, COPY, activity reset and rollback through restart. Transport and
write deadlines remain separate limits. The unchanged dump now stops at line 13
on transaction_timeout. Qualification passes 254 Rust/22 Python tests, 2,074 SQL
comparisons and all wire/transaction/ActiveRecord checks. Full restore and actual
Discourse boot remain open.

Previous slice: [011b42 lock timeout](LOCK-TIMEOUT.md) replaces the fixed 30-second
acquisition guard with a real session setting. Zero disables the timer; positive
values bound each database-mutex wait and return 55P03 without a mutation.
89 settings/protocol comparisons and real contention checks pass against PostgreSQL,
including timed writes, fresh Parse deadlines, Sync recovery and release of disabled
waits. Paused-clock tests cover waiting beyond the old guard and dropped waiters.
Fractional/exponent inputs remain explicit gaps; database-wide serialization remains.
The unchanged dump now stops at line 12 on idle_in_transaction_session_timeout.
253 Rust/22 Python tests, 2,074 SQL comparisons and all wire/transaction/ActiveRecord
checks pass. Full restore and application boot remain open.

Previous slice: [011b41 disabled statement timeout](STATEMENT-TIMEOUT.md)
exposes the actual disabled state through session settings. Only signed decimal
integer zero is supported; enabled timers and other spellings fail explicitly.
59 focused successful protocol comparisons pass, with six unsupported cases
recorded separately. The strict dump advances to line 11, `SET lock_timeout = 0`.
The independent 30-second lock guard is unchanged; configurable waits are next.
Qualification passes 249 Rust/22 Python tests, 2,074 SQL comparisons and all wire,
transaction and ActiveRecord suites. Full restore and application boot remain open.

Previous slice: [011b40 sequence restoration](DISCOURSE-SEQUENCE-RESTORE.md)
qualifies all 367 captured setval calls alongside the selected schema/data import.
All 734 nextval results match PostgreSQL across two restarts, with all 6,302 rows
unchanged. No engine change was needed. Strict original dump replay stops at line
10, `SET statement_timeout = 0`, SQLSTATE 42704. Full restore and application boot
remain unqualified. Lint, 248 Rust/22 Python tests and 92 specs pass; broader engine
qualification remains in 011b39.

Previous slice: [011b39 catalog capacity](CATALOG-CAPACITY.md) qualifies a general
1,024 combined table/sequence limit while retaining the 32 MiB catalog budget.
All 401 captured tables and 367 sequences coexist, with the two original enums,
367 ownership declarations and 366 defaults. All 401 original COPY blocks load
6,302 rows; their text-wire row multisets match PostgreSQL before and after
restart. Native halfvec is preprovided. This is selected-schema/data qualification,
not a full dump restore: extensions, functions, views, indexes, added constraints,
triggers and sequence positions remain outside this probe. Discourse boot is next
only after the remaining import and query gates. Autocommit DDL probes timed out;
the passing combined probes use explicit transactions.
Qualification passes 248 Rust/22 Python tests, 2,074 baseline SQL comparisons,
124 storage tests and all wire, transaction and ActiveRecord suites.

Previous slice: [011b38 native halfvec](HALFVEC.md) adds finite half-precision
vectors, dimension modifiers, wire codecs and durable values against pinned
pgvector 0.8.7. All 401 original table declarations now pass the prerequisite-aware
audit, with native halfvec preprovided and original enum declarations loaded.
The three unchanged embedding-table CREATE/COPY blocks match PostgreSQL and
survive restart. Full catalog capacity, extension installation, separate DDL/data
and application startup remain unqualified. Constant-expression dimension
metadata and prepared-error phase differences are recorded explicitly.
Qualification passes 246 Rust/22 Python tests, 2,074 baseline SQL comparisons,
122 storage tests and all wire, transaction and ActiveRecord suites. Focused
pgvector checks include 571 exact conversations and all 63,488 finite half words.

Previous slice: [011b37 catalog-backed enums](ENUMS.md) adds immutable definitions,
durable type identities, declared-order values, wire labels and recovery checks.
Both original enum CREATE TYPE statements and their dependent empty CREATE/COPY
blocks match PostgreSQL through restart. The prerequisite-aware table audit is
398/401; three halfvec declarations remain. This audit loads original type
prerequisites and differs from the old independent empty-catalog audit. Full import
and Discourse boot remain unqualified. Qualification passes 241 Rust/22 Python
tests, 2,074 SQL comparisons, 118 storage tests and all wire, transaction and
ActiveRecord suites. The final namespace regression passes separately; commands
and hashes are in the milestone evidence.

Previous slice: [011b36 integer ranges](INT4RANGE.md) adds canonical int4range
values, comparison, text/binary codecs, executable input functions and recovery.
The original summary_sections CREATE and empty COPY match PostgreSQL and survive
restart. Independent CREATE acceptance is 396/401; the five remaining declarations
need two custom enums and halfvec. Full import and actual Discourse boot remain
unqualified. Qualification passes 234 Rust/22 Python tests, 2,055 SQL comparisons,
113 storage tests and all wire, transaction and ActiveRecord suites.

Previous slice: [011b35 random UUID defaults](RANDOM-UUID.md) adds secure runtime
version-4 generation, per-row executable defaults and explicit entropy failures.
The original dsa_statement_of_records declaration now passes unchanged, moving
independent CREATE acceptance to 395/401. Full import and actual Discourse boot
remain unqualified. Qualification passes 230 Rust/22 Python tests, 2,013 SQL
comparisons, 111 storage tests and all wire, transaction and ActiveRecord suites.

Previous slice: [011b34 numeric precision/scale](NUMERIC-TYPMODS.md) adds exact
rounding before overflow, signed scale, type metadata and recovery validation
while retaining legacy unconstrained Numeric storage. All six original numeric
modifier declarations pass, moving independent CREATE acceptance from 388 to
394/401. Qualification passes 230 Rust/22 Python tests, 2,005 SQL comparisons,
108 storage tests and all wire, transaction and unchanged ActiveRecord suites.
Full import and actual Discourse boot remain unqualified.

Previous slice: [011b33 UUID values](UUID.md) preserves all 128 bits through typed
SQL, text/binary parameters and results, COPY, stored defaults and recovery.
Independent original CREATE acceptance improves from 385 to 388/401. Three UUID
declarations now pass; dsa_statement_of_records still needs gen_random_uuid().
All four UUID tables are empty in the retained fixture. Qualification passes
228 Rust/22 Python tests, 1,896 SQL comparisons, 106 storage tests and all wire,
transaction and unchanged ActiveRecord suites. Full import and actual Discourse
boot remain unqualified.

Previous slice: [011b32 typed tsvector values](TSVECTOR.md) retains normalized
lexemes, positions and weights through typed SQL, wire results, COPY and recovery.
The original three populated search tables import all 31 rows unchanged and match
PostgreSQL after restart. Independent CREATE acceptance improves from 379 to
385/401. Qualification passes 225 Rust/22 Python tests, 1,868 SQL comparisons,
104 storage tests and all wire, transaction and unchanged ActiveRecord suites.
Text-search generation, matching/ranking, full restore and actual Discourse boot
remain unqualified.

Previous slice: [011b31 wide tables](WIDE-TABLES.md) qualifies schemas through 128
columns with bounded metadata/value accounting, complete wire results and crash
recovery. The unchanged 85-column user_options CREATE and COPY import all three
rows, matching PostgreSQL before and after restart. Independent CREATE acceptance
improves from 378 to 379/401. Qualification passes 222 Rust/22 Python tests,
1,822 SQL comparisons, 102 storage tests and all wire, transaction and unchanged
ActiveRecord checks. Full restore and Discourse boot remain unqualified.

Previous slice: [011b30 named CHECK constraints](CHECK-CONSTRAINTS.md) enforces
false-only rejection on INSERT/COPY, after NOT NULL and in name order. Definitions
participate in prepared-schema identity and cached row validation, and recovery
rejects invalid expressions or violating rows. Independent original CREATE
probes improve from 373 to 378/401, including topics with both category/archetype
checks. UUID/search types, numeric modifiers, extension types and catalog limits
remain. Qualification passes 218 Rust/22 Python tests, 1,810 SQL comparisons,
100 storage tests and all wire, transaction and ActiveRecord suites. Full import
and actual application boot are still unqualified.

Previous slice: [011b29 exact numerics](NUMERIC.md) clears decimal defaults without
substituting floating-point literals. Exact digits/scale, integer rounding,
numeric-to-float8 casts, binary results and durable defaults are qualified.
214 Rust/22 Python tests, 1,794 SQL statements, 98 storage tests and all wire,
transaction and unchanged ActiveRecord checks pass. Independent original CREATE
probes improve from 365 to 373/401, including posts. Topics now reaches named
CHECK constraints; those require real enforcement next. Numeric modifiers, other
types and resource limits also remain. Full import/boot is still unqualified.

Previous slice: [011b28 transaction timestamps](CURRENT-TIMESTAMP.md) exposes
CURRENT_TIMESTAMP/now() and durable execution-time defaults. Literal timestamptz
defaults retain their definition-time timezone. Qualification: 211 Rust/22 Python,
1,730 SQL statements, 96 storage tests and all wire/transaction/ActiveRecord checks.
Independent probes accept 365/401 original captured CREATE TABLE declarations,
including all 14 clock defaults across 13 tables. This is not a full import.
Decimal defaults block core posts/topics next; types, constraints, catalog limits
and actual application replay remain open. Whole upstream score stays 2/235.

Previous slice: [019 preallocated WAL](PREALLOCATED-WAL.md) initializes capacity
ahead of writes and validates a checksummed logical end/base/last sequence.
Checkpoints reset that boundary without shrinking the file. Existing stores
retain their legacy format; damaged boundaries fail closed. Paired 10k COMMIT
median falls 48%, full-batch median 28%, to 1.25x/1.17x PostgreSQL. The measured
fresh initialization/growth/checkpoint lifecycle improves 14%; capacity remains
at its high-water size. Smaller-workload means are noisy and do not improve.
Qualification: 207 Rust/22 Python, 94 storage, 1,725 SQL and all wire/transaction/
ActiveRecord checks. No new SQL coverage; clock defaults remain next for Discourse.

Previous slice: [018 WAL sync investigation](WAL-SYNC-INVESTIGATION.md) rejects a
sync_data-only candidate after paired engine runs show no consistent improvement.
Filesystem probes show initialized-space writes about 2.4x to 2.5x faster than
growing/fsync writes, excluding setup cost. This is a target for a separate
versioned WAL/recovery design, not an implemented engine speedup. Engine source
is unchanged; 207 Rust/22 Python tests and lint pass, with acknowledged values
recovered in all three measured engines at both sizes. No new SQL coverage.

Previous slice: [017 COMMIT phase profile](COMMIT-PHASE-PROFILE.md) adds optional
build-time instrumentation and balanced normal/profile/PostgreSQL controls.
WAL sync accounts for about 89% of instrumented ordinary publication time at both
catalog sizes. Normal 10k COMMIT medians are 0.547 ms ordinary and 4.717 ms
checkpoint, versus PostgreSQL's 0.236 ms overall. Profiling overhead is recorded;
no storage policy changes. Qualification: 207 Rust tests in each build, 22 Python,
78 storage and seven transaction tests, plus recovery in all measured engines.
Prior SQL/ActiveRecord coverage remains unchanged and was not rerun this slice.
Next performance investigation is WAL sync/growth; clock defaults remain next
for the Discourse milestone.

Previous slice: [016 commit performance](COMMIT-VALIDATION-PERFORMANCE.md) reuses
successful row validation under exact types/NOT NULL rules and incrementally
accounts for encoded append sizes. Deserialized and changed rows still validate;
catalog metadata, memory limits and checkpoint bounds remain enforced. At 10k
background rows, paired batch latency falls 38%, to 1.55x PostgreSQL, while COMMIT
alone remains 2.26x. Qualification: 1,725 SQL comparisons, 207 Rust/19 Python tests,
78 storage tests and all client suites. This adds no SQL coverage.

Previous slice: [015 incremental WAL](INCREMENTAL-WAL.md) writes metadata and
keep/append/replace row operations, retaining full checkpoints, validation and
durability ordering. Legacy snapshot records remain readable. WAL-only bytes fell
99.85% in the recorded workload; balanced checkpoint-enabled batches improved
1.32x and 3.02x at the two measured sizes. Host noise remains significant.
Qualification: 1,725 SQL comparisons, 202 Rust/19 Python tests, 78 storage tests
and all client suites. Clock defaults remain the next functional gate.

Previous slice: [014 write execution performance](WRITE-PERFORMANCE.md) shares
immutable rows and caches exact logical payload budgets. Time outside COMMIT
improved by 1.3x to 2.1x; complete 1,000-row-catalog batches improved 1.11x.
10,000-row COMMIT timings were too noisy to claim an overall speedup. Full-catalog
validation, WAL records and durability remain intact. Qualification: 1,725 SQL
comparisons, 199 Rust/19 Python tests, 71 storage tests and all client suites.
Clock defaults remain the next functional gate.

Previous slice: [013 read execution performance](READ-PERFORMANCE.md) replaces
single-table source copies with borrowed scans while preserving budgets, errors,
ordering, snapshots and joined-row release. Balanced six-round comparisons show
median read speedups of 1.4x to 3.6x; PostgreSQL remains faster. Writes are
unchanged. Qualification: 1,725 SQL comparisons, 195 Rust/19 Python tests,
71 storage tests and all wire/client suites. Clock defaults remain next.

Previous measurement: [012 PostgreSQL comparison](POSTGRES-BENCHMARK.md) qualifies
the same warm reads and synced transaction batches at 1,000 and 10,000 rows,
with validated results, raw samples and process-crash recovery on both engines.
PostgreSQL is faster on the measured workloads; Squeal uses less process-tree PSS.
No engine optimization or additional SQL compatibility credit is claimed.

Previous engine slice: [011b27 timestamptz](TIMESTAMPTZ.md) adds distinct UTC instants,
pinned UTC/Los Angeles conversion, phase-correct prepared inputs, strict mixed
comparisons, binary codecs and durable validation. Qualified finite UTC years
are 0001 through 9998, plus infinities. Current checks: 1,725 SQL comparisons,
190 Rust/18 Python tests, 71 storage tests and all wire/client suites.
CURRENT_TIMESTAMP/now() defaults remain next; full Discourse import/boot and
remaining schema/catalog gates are still open. Whole upstream score stays 2/235.

Previous slice: [011b26 transaction clocks](TRANSACTION-CLOCK.md) adds transient
message/transaction epochs and explicit execution context, captured before lock
waits and retained through prepared, COPY and failed-transaction lifecycles. It
adds no SQL functions or timestamptz type. Qualification passed 181 Rust/15 Python
tests, the unchanged 1,662 SQL comparisons, 69 storage tests and all wire/client
regressions. [Remaining timestamp-default gates](CURRENT-TIMESTAMP-PLAN.md) are
real timezone-aware values/conversions, followed by clock expressions/defaults.
Full Discourse import/boot remains unqualified; upstream remains 2/235, not rerun.

Previous slice: [011b25 named NOT NULL](NAMED-NOT-NULL.md) preserves explicit and
generated constraint names, including declaration-order collisions, schema-wide
generation, durable migration and prepared schema validation. Qualification passed
1,662 SQL comparisons, 174 Rust/15 Python tests, 69 storage tests, all wire and
transaction suites, and the real ActiveRecord workflow. A shared-server wire-test
cleanup race was fixed with isolated server fixtures. Next are transaction-time
timestamp defaults and remaining constraints/catalog/import gates. Discourse boot
remains unqualified; whole upstream coverage is still 2/235, not rerun.

Previous slice: [011b24 catalog-aware regclass](REGCLASS.md) adds real stored relation
references, catalog-aware casts/output, text/binary codecs and the dump's explicit
sequence/default casts. Qualification covers 1,636 differential statements,
172 Rust/15 Python tests, 66 storage tests and the real ActiveRecord workflow.
Prepared stale-literal rejection and unsupported dependency-bearing defaults are
reported separately from exact parity. Dynamic catalogs and full Discourse
import/replay/boot remain open; whole upstream files remain 2/235, not rerun.

Previous slice: [011b23 durable relation identities](RELATION-IDENTITIES.md) assigns
real table/sequence OIDs independently of sequence value identities. Reservation
high-water marks survive rollback and restart, and dropped names never alias old
identities. Current checks: 169 Rust/15 Python tests, 64 storage tests, unchanged
1,583 differential statements and passing ActiveRecord regression. SQL regclass,
dynamic pg_class, full import/replay and Discourse boot remain unqualified.

Previous slice: [011b22 sequence ownership](SEQUENCE-OWNERSHIP.md) implements real
OWNED BY lifecycle dependencies, detach/retarget, atomic owner-table drops and
recovery/migration. Unchanged ActiveRecord exercises the ownership lifecycle.
The [regclass plan](REGCLASS-PLAN.md) separates durable relation identities from
catalog-aware casts/codecs. Discourse still has not booted against Squeal.

Previous slice: [011b21 ALTER DEFAULT](ALTER-DEFAULTS.md) installs/removes defaults
after table creation, including sequence dependencies and WAL/checkpoint recovery.
The unchanged ActiveRecord adapter passes this workflow. Current qualification:
1,583 differential statements, 161 Rust/15 Python tests, 61 storage tests.
Discourse import/replay/boot remains unqualified. Read-only adapter queries are
not a running read-only forum. Full upstream files remain 2/235, not rerun.
The older slice narratives below retain their original scope and counts.

The unchanged ActiveRecord adapter now passes type discovery, typed table reads,
prepared reuse, commit, rollback and failed-transaction recovery. Slice 007i3
completes the bounded [adapter qualification](ADAPTER-OPERATIONS.md) gate with
matching independent reference results. Immutable [type catalogs](TYPE-CATALOGS.md)
describe actual supported input routines. The [011a reference capture](DISCOURSE-CAPTURE.md)
now passes 50 anonymous HTTP checks against PostgreSQL, with 293 distinct SQL
texts retained. [011b1 snapshot audit](DISCOURSE-IMPORT.md) accounts for 401 tables
and 6,302 rows; runtime plugins were disabled but plugin schema objects remain.
[011b2 reference restore](DISCOURSE-RESTORE.md) matches the entire logical dump
and all live table counts, with a 3,716-column type manifest. Next are bounded
engine import slices. 011b3 implements [smallint](SMALLINT.md), including stored
values, coercions, binary parameters/results and crash recovery. 011b4 adds
[varchar](VARCHAR.md) with bounds, Unicode length semantics and wire typmods.
Subsequent slices add [timestamp](TIMESTAMP.md), [float8](FLOAT8.md),
[public/pg_catalog relation resolution](RELATION-NAMESPACES.md),
[atomic text COPY](COPY-TEXT.md), [bytea](BYTEA.md), corrected
[unary sign precedence](UNARY-SIGNS.md) and [date](DATE.md).
The parallel import batch adds [inet](INET.md) and [json](JSON.md), qualified
independently against PostgreSQL and through real ActiveRecord operations.
JSONB is separate work; json preserves input text and has no equality/order
operators. The [array/schema dependency audit](ARRAY-IMPORT-PLAN.md) records
40 array columns and 1,073 defaults. [Typed arrays](ARRAYS.md) now implement
the five measured element types, including shape, bounds, codecs and recovery.
Broader array operators, JSONB, defaults, sequences and constraints remain gaps.
Discourse boot against Squeal and model introspection remain unqualified.

This builds on transactional [settings](SESSION-SETTINGS.md), generic
[IN expressions](IN-EXPRESSIONS.md), LEFT JOIN, catalog scalar types and genuine
[type input functions](TYPE-INPUT.md). Named and unnamed prepared statements,
bounded Bind-time snapshots, schema revalidation and extended-cycle transaction
ownership remain covered by the existing driver and protocol checks.
Portal suspension, broader catalog/schema support and constant-folding/error-phase
differences remain separate work. See .arf/ROADMAP.md for the application gates.
The latest verified whole-test score is 101/235.

- Target: PostgreSQL 18.7, official source archive and regression fixtures verified.
- Reference PostgreSQL: **235/235 unchanged upstream tests passed**.
- Squeal: **101/235 unchanged upstream tests passed** including `test_setup`, `boolean`, `char`, `name`, `varchar`, `text`, `int2`, `int4`, `int8`, `oid`, `float4`, `float8`, `bit`, `txid`, `uuid`, `enum`, `money`, `pg_lsn`, `regproc`, `md5`, `numerology`, `point`, `lseg`, `line`, `box`, `path`, `polygon`, `circle`, `time`, `timetz`, `inet`, `macaddr`, `macaddr8`, `misc_sanity`, `comments`, `unicode`, `xid`, `mvcc`, `database`, `euc_kr`, `copyselect`, `copydml`, `copyencoding`, `create_function_c`, `create_operator`, `create_schema`, `index_including`, `index_including_gist`, `create_cast`, `typed_table`, `roleattributes`, `hash_func`, `infinite_recurse`, `sanity_check`, `select_into`, `select_implicit`, `select_having`, `case`, `hash_index`, `delete`, `namespace`, `spgist`, `init_privs`, `security_label`, `lock`, `replica_identity`, `drop_operator`, `password`, `alter_operator`, `async`, `dbsize`, `sysviews`, `tid`, `tidscan`, `tidrangescan`, `collate.utf8`, `create_role`, `psql_crosstab`, `psql_pipeline`, `write_parallel`, `vacuum_parallel`, `maintain_every`, `portals_p2`, `portals_inflight`, `dependency`, `bitmapops`, `combocid`, `xmlmap`, `functional_deps`, `advisory_lock`, `indirect_toast`, `json_encoding`, `jsonpath_encoding`, `prepare`, `reloptions`, `hash_part`, `partition_info`, `predicate`, `numa`, `compression_pglz`, `event_trigger_login`.
- In-memory tables, inserts, cross joins, filtering, ordering, typed scalar values,
  boolean casts and three-valued logic work.
- Explicit transactions support commit, rollback, failed states and transactional DDL
  under a database-wide serialization lock. Unnamed extended cycles preserve these semantics.
- Optional --data-dir storage uses synced delta WAL and full checkpoints, with
  process-crash recovery tests. Without --data-dir, operation remains volatile.
- SELECT LIMIT/OFFSET supports sorted/filtered pages, NULL/ALL and int8 count
  boundaries. The broader SQL/catalog epic remains in progress.
- COALESCE selects a common scalar type, preserves result metadata and evaluates
  only through the first non-NULL argument. See [scope](COALESCE.md).
- NULLIF preserves equality operand types and evaluates both arguments.
  GREATEST/LEAST choose a common type, evaluate every argument and ignore NULLs.
  Unsupported-operator errors include PostgreSQL's wire hint field.
- Explicit inner and left joins bind predicates against their two operands,
  preserve duplicate matches and apply bounded nested-loop execution. Left joins
  preserve unmatched left rows with NULLs in right-hand columns.

The clean-revision Squeal pass at `4e0a1e4a645d988fdc619803108af3fe7b8a8b06`
is retained under `evidence/runs/1795800185346522163-3525263-squeal/`.
[Committed milestone evidence](../evidence/milestones/002-boolean.json) records
the original report hash, binary fingerprint and identical SHA-256 hashes for
the upstream expected output and Squeal output. The reference baseline is under
`evidence/runs/1795745627637598652-1747041-reference/`.
Raw runs and built tools remain local ignored artifacts.

The Squeal negative-control run at
`evidence/runs/1795800265446647696-3527350-squeal/` deliberately changed only a
disposable expectation, failed with the expected diff, and recorded zero passes.

## Validation

Slice 007i2e passes 81 Rust tests, six bootstrap tests, 576 exact SQL comparisons
and 525 internal-char protocol conversations covering every byte value in both
output formats. Source behavior, commands and scope are in INTERNAL-CHAR.md.

Slice 007i2d passes 79 Rust tests, six bootstrap tests and 541 exact SQL comparisons,
including 31 new name queries and 21 new name protocol conversations. Commands
and scope are recorded in NAME.md.

Slice 007i2c passes 78 Rust tests, six bootstrap tests, 510 exact SQL comparisons
and 26 new OID protocol conversations. The real Ruby client probe still qualifies.
The OID document records source behavior, commands and limits.

Slice 007i2b passes 76 Rust tests, six bootstrap tests, 446 exact SQL comparisons,
four new left-join protocol comparisons and two persistent scripts. The named
wire suite now has 18 cases, including left-join snapshot preservation. The
existing 23 extended-wire, 14 simple-wire, seven transaction and 18 storage
cases pass. Formatting and Clippy pass. Commands are recorded in JOINS.md.

Slice 007i2a passes 75 Rust tests, six bootstrap tests, 413 exact SQL comparisons,
13 IN wire conversations and the existing wire/transaction suites. One explicit
probe records the existing Bind-versus-Execute constant-folding difference.
A fresh full diagnostic completed all 235 files with two qualified passes;
the IN document records commands and evidence.

Slice 007i1 passes 73 Rust tests, six bootstrap tests and 18 settings-wire tests,
plus the existing SQL, wire, transaction, storage and Ruby client suites below.
The settings document records commands, reference evidence and adapter progress.

Slice 007h1 passes 70 Rust tests (63 server, seven runner), six bootstrap tests,
17 named-wire cases, 23 unnamed extended-wire cases, 378 exact SQL comparisons
plus scripts, 14 simple-wire cases, seven transaction cases and 18 storage cases.
Formatting and Clippy pass. Real Ruby prepare/exec_prepared qualifies against
both engines; the final working-tree report is preserved in
`evidence/milestones/007h1-ruby-client.json`, originating at
`evidence/runs/1796063552072480656-2081859-ruby-client/report.json`.
The unchanged boolean file passed at
`evidence/runs/1796063543472567501-2075766-squeal/`. Whole-file credit remains 2/235.

Twenty-six independent PostgreSQL portal conversations are preserved in
`evidence/milestones/007h-portal-reference.json`. Their Bind visibility and DROP
protection findings resulted in snapshots and weak lifetime tracking before this
slice was completed. A test fixture initially used unsupported implicit aliases;
it was corrected to explicit AS. A later lint failure identified a now-test-only
execution helper, which was scoped accordingly; lint and remaining checks passed.
The final aggregate-snapshot-budget case was added after the full chain, and all
17 named-wire cases passed again, including capacity recovery after an error.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-named-wire && make test-extended-wire && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '~/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
nix-shell --run '~/discourse/bin/discourse-env python3 tests/activerecord_probe.py > evidence/runs/activerecord-next-gate.json'
```

The last command is a diagnostic, not a passing adapter gate: PostgreSQL
initializes and executes named reads; Squeal rejects
`SET client_min_messages TO 'warning'` with 0A000. Its report explicitly says
qualified=false and is retained in `evidence/milestones/007i-activerecord-baseline.json`.
The adapter's observed max_rows-zero path permits 007i to follow named retention
without waiting for 007h2 suspension. The parent 007h remains incomplete.

Slice 007g passes 65 Rust tests (58 server, seven runner), six bootstrap tests,
23 raw extended-wire cases, 378 exact SQL differential statements plus scripts,
14 simple-wire cases, seven transaction cases and 18 storage cases. Formatting
and Clippy pass. Real Ruby 4.0.9 / pg 1.7.0 / libpq 18.6 qualifies against both
PostgreSQL 18.7 and Squeal, including text/binary parameters, writes, rollback
and same-connection recovery. Qualification evidence is retained at
`evidence/milestones/007g-ruby-client.json`, with the original working-tree run at
`evidence/runs/1796062097066981523-1730657-ruby-client/report.json`.

Forty independent PostgreSQL protocol conversations are preserved in
`evidence/milestones/007g-protocol-reference.json`; these are reference evidence,
not Squeal passes. The unchanged boolean file passed in
`evidence/runs/1796062066082582318-1728796-squeal/` on the precommit working tree.
The total unchanged upstream score remains 2/235.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-extended-wire && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '~/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

The full chain passed with 22 extended-wire and 16 storage cases. The final
failed-block description case and two durable extended cases were then added;
extended-wire, Ruby qualification, storage and lint passed again. See the
[bounded scope and remaining gaps](EXTENDED-PROTOCOL.md).

Slice 007f adds eleven direct session tests for implicit publication, BEGIN
promotion, failed explicit lock release, command boundaries, preparation/value
errors, disconnect, durable recovery and fail-closed storage errors. The
reference probe records ten raw-wire PostgreSQL cases with full message payloads
and observer snapshots in `evidence/milestones/007f-transaction-reference.json`.
Wire discard and message routing remain unimplemented, explicitly assigned to
007g rather than claimed from these internal tests.

The existing TCP test that expected an aborted block to retain its lock until
disconnect was updated to verify immediate release and retained E status,
matching the independently measured PostgreSQL behavior. See
[session scope](EXTENDED-TRANSACTIONS.md).

Validation passes: 60 Rust tests (53 server, seven runner), six bootstrap tests,
378 exact differential statements and existing scripts, 14 wire cases, seven
transaction cases, 16 storage cases, formatting and Clippy. The unchanged
boolean file passed on the precommit working tree in
`evidence/runs/1796057314453792656-1216541-squeal/`. The whole-test score remains
2/235; only boolean was rerun for this slice.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

SQL and wire checks passed before the old lock-retention assertion was corrected.
After that test correction and one additional parameter-failure test, test/lint,
transaction, storage and upstream checks were rerun successfully.

Slice 007e passes 49 Rust tests (42 server, seven runner), six bootstrap tests,
378 exact PostgreSQL differential statements plus the existing scripts,
14 wire cases, seven transaction cases and 16 storage cases. Formatting and
Clippy pass. Eleven new engine tests cover write preparation, parameter
assignment, atomic failure, schema checks and current row/payload limits.
The 32 real PostgreSQL preparation observations are committed separately in
`evidence/milestones/007e-write-reference.json`. Target-list diagnostic text
and caret parity remain incomplete, documented in [write scope](WRITE-PREPARATION.md).
The unchanged boolean file passed again in
`evidence/runs/1796056895139782424-1151937-squeal/` on the precommit working tree.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

The initial chain passed tests/lint then exposed an existing target-list
diagnostic mismatch in a new exact comparison. Those diagnostics remain
covered by SQLSTATE engine tests and explicitly outside exact-text parity;
the final SQL/wire/transaction/storage/upstream chain passed after scoping
the exact probes to supported diagnostics. No upstream fixtures were altered.

Slice 007d infers supported parameter types in PostgreSQL analysis order, without
values or global state. Earlier parameter occurrences retain their captured type
until final consistency validation; unresolved gaps and conflicts fail explicitly.
Fixed-declaration preparation remains separate. The inferred plan contains only
ordinary typed parameter nodes after preparation. See
[inference scope](PARAMETER-INFERENCE.md) and its 32-case real reference audit.
Validation passed 38 Rust tests, six bootstrap tests, 363 differential statements
and scripts, 14 wire tests, seven transaction tests, 16 storage tests and lint.
The unchanged boolean test passed at
`evidence/runs/1796056155059517448-1030006-squeal/` before commit. Remaining gates
are queued as 007e through 007i and 011a/011b; no wire inference support is implied.

Slice 007c keeps parameter identities in the bound plan and supplies typed values
separately at execution, including expressions, joins, ordering and pagination.
Validation rejects missing/mismatched values, int4 overflow, NUL text and payload
violations before evaluating even LIMIT 0 queries. Incremental result accounting
prevents repeated large parameters from allocating a full oversized result row.
See [parameter scope and commands](PARAMETERS.md) and the
[PostgreSQL source and 15-case reference audit](PARAMETERS-AUDIT.md).
The full command passed 30 Rust tests, six bootstrap tests, 363 differential
statements and comparison scripts, 14 wire tests, seven transaction tests,
16 storage tests, formatting and Clippy. Unchanged boolean passed at
`evidence/runs/1796052611329680307-575306-squeal/` before commit. Type inference,
wire parameter decoding and DML preparation remain unimplemented.

Slice 007b routes SELECT execution through one bound plan whose metadata can be
described without evaluating rows or expressions. The plan borrows its catalog;
it is not a retained session prepared statement. See [preparation scope and
exact command](SELECT-PREPARATION.md). Validation passed 22 Rust tests, six
bootstrap tests, 363 differential statements and scripts, 14 wire checks, seven
transaction checks, 16 storage checks, formatting and Clippy. The unchanged
boolean test passed at `evidence/runs/1796016698323540917-3022769-squeal/` before
commit. Parameters and protocol messages are still unsupported; this establishes
the nonexecuting binding boundary needed for those next steps.

The [client audit](CLIENT-COMPATIBILITY-AUDIT.md) and
[Discourse workload audit](DISCOURSE-WORKLOAD-AUDIT.md) separate source findings
from actual application execution. No Discourse or ActiveRecord boot against
Squeal is claimed. The [Ruby client probe](RUBY-CLIENT.md) measures simple-query
behavior with the actual pg gem and explicitly fails extended-query qualification
until parameterized protocol operations work. None of this increments the
unchanged-upstream score. Next implementation needs typed parameters and a
nonexecuting prepare/describe interface, then proper extended-cycle transactions.

Slice 007a's real Ruby pg baseline is measured: simple query results and metadata,
UTF8, transactions and SQL-error recovery matched reference PostgreSQL. Squeal
exec_params was rejected fatally; normal qualification correctly exited 1.
Diagnostic and qualification reports are linked in RUBY-CLIENT.md. The baseline
measurement is complete, but the client gate remains unqualified. All 18 Rust
tests, six bootstrap tests, formatting and Clippy passed. No engine behavior was
changed in this audit/probe slice.

Slice 005g adds typed searched CASE, binding all branches and evaluating only
through the first true predicate at runtime. ELSE-first type selection, output
labels, unknown values and transaction failure behavior are compared with pinned
PostgreSQL. See [CASE scope and exact commands](CASE.md). Validation includes
363 differential statements and comparison scripts, 14 wire checks, seven
transaction checks, 16 storage checks, and the unchanged boolean pass at
`evidence/runs/1795982680188071041-1501501-squeal/` before commit. The additional
depth/SQLSTATE regression brings Rust coverage to 18 tests plus six bootstrap tests.

Slice 005f removes duplicate projected rows before sorting and pagination while
retaining input work and payload bounds. NULLs compare equal during duplicate
removal; ordering expressions must be selected. See [DISTINCT](DISTINCT.md) for
the exact command, behavior and exclusions. Validation passed: 17 Rust tests,
six bootstrap tests, 308 differential statements and comparison scripts, 14 wire
checks, seven transaction checks, 16 storage checks, formatting and Clippy.
The unchanged boolean test passed at
`evidence/runs/1795972855352581409-965209-squeal/` before commit. Upstream fixture
files and the qualified whole-test score are unchanged.

Slice 005e follows PostgreSQL's output-name and ordinal ORDER BY resolution.
Bare aliases take precedence over input names, while qualified and compound
expressions retain input scope. Duplicate aliases require identical expressions.
Ordinal errors bind before execution, including on empty inputs and LIMIT 0.
See [ordering scope and exact validation command](ORDERING.md).

Validation exited 0: 16 Rust tests, six bootstrap tests, 251 differential SQL
statements and comparison scripts, 14 wire checks, seven transaction checks,
formatting and Clippy. The unchanged boolean test passed at
`evidence/runs/1795963953330116868-608923-squeal/` before commit. No storage format,
transaction model, upstream fixtures or compatibility qualification changed.

The [comments audit](COMMENTS-AUDIT.md) establishes an additional standalone
pass at clean revision `52b8c63`, using fresh reference and Squeal databases.
Both engines reject the negative control. All 14 reference-runner scenarios,
15 Rust tests, six bootstrap tests and lint pass.
[Hashed evidence](../evidence/milestones/010-comments.json) records the exact
commands, report hashes, original SQL hashes and matching output hashes.

The new full diagnostic completed all 235 results in 11.789 seconds: two raw
matches and qualified passes (boolean, comments), one independent failure
(test_setup), and 232 prerequisite-blocked results. It exited 1 for mismatches
without timeout or crash. This is client/server pipeline coverage, not proof
of general comment lexing or broader SQL compatibility.

### Historical first full diagnostic

The full unchanged 235-test schedule completed at clean engine revision
`626e7a992d480a3411d6ae22b14ac44680d94192` in 21.331 seconds. Source and tool
verification passed; pg_regress returned 1 for mismatches. There was no timeout
or server crash. Evidence is retained at
`evidence/runs/1795906000466703071-2553232-squeal/`, with a
[committed hashed summary](../evidence/milestones/009-core-diagnostic.json).

| Diagnostic outcome | Count |
| --- | ---: |
| Completed raw TAP results | 235 |
| Exact raw output matches | 2 |
| Raw output mismatches | 233 |
| Prerequisite-qualified passes | 1 |
| Independent failures | 1 |
| Blocked by conservative prerequisites | 233 |

In this historical report, boolean qualified and comments matched byte-for-byte
but remained blocked by 40 conservative prerequisites. Slice 010 subsequently
verified its independence; the historical report retains its original score.
This diagnostic is not a claim of 233 independent SQL failures.

test_setup is the independent failure. Its retained output directly shows missing
SET, schema privileges, tablespaces, char/float8/int2/point types and VACUUM, with
missing fixture tables following failed creation. Later tests also contain real
feature gaps, but this run does not disentangle every mismatch from failed setup.
For example, join.sql reaches its own initial tables and inserts, then reports
unsupported temporary tables, DEFAULT VALUES and ANALYZE before broader join
coverage. Do not implement those commands as no-ops to advance the score.

The exact invocation, file/address-space limits, 120-second subprocess timeout
and 600-second outer timeout are in the committed summary. Client output runs
under its owned directory; this is not a complete filesystem/network sandbox.
Reporting validation covered 13 real reference-runner scenarios, including
Squeal positive/negative controls. Combined code validation passed 15 Rust tests,
six bootstrap tests and lint after integration.

Inner-join slice: 214 independent statements and the transaction/header scripts
match PostgreSQL exactly. Fourteen wire cases include joined type OIDs, duplicate
rows, empty schemas and command tags. Unit checks cover unsupported join forms,
depth limits, candidate bounds and LIMIT 0 binding without runtime source work.

```sh
nix-shell --run 'cargo fmt && make test-sql && make test-wire'
nix-shell --run 'make test && make lint && make test-transactions && make test-storage && make test-upstream'
```

Source subtrees remain materialized for nonzero LIMIT; general optimizer-dependent
error order is not claimed. An empty comma source does not suppress runtime errors
in another subtree. See [join scope](JOINS.md).
Both commands exited 0. Eleven Rust tests, six bootstrap tests, seven transaction
cases and sixteen storage cases passed. The unchanged boolean test passed at
`evidence/runs/1795905826464923222-2546585-squeal/`.

NULL comparison slice: 168 differential statements, the existing transaction and
header scripts, and four new transaction/header scripts match PostgreSQL exactly.
Thirteen wire cases include new expression types, NULL encoding and column labels
for populated and empty results. Common-type extraction preserves COALESCE checks.
Ten Rust tests and six bootstrap tests pass, along with formatting and Clippy.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire'
nix-shell --run 'make test-transactions && make test-storage && make test-upstream'
```

Both commands exited 0. Seven transaction cases and sixteen storage cases passed,
including persisted NULLIF and extrema results after SIGKILL. The unchanged boolean
test passed at `evidence/runs/1795890988923507321-1705499-squeal/`; the exact
whole-test score remains 1/235.

The [next compatibility audit](NEXT-COMPATIBILITY.md) identified candidate whole
tests and fixture dependencies. Its reporting gap was subsequently addressed by
slice 009, and the full diagnostic is recorded above. The expression slice itself
did not establish a new whole-test pass.

COALESCE slice: the differential suite now contains 99 independent statements,
plus a persistent-session transaction script and a result-label comparison.
Wire checks cover common-type OIDs, default labels and NULL data for empty and
nonempty results. Storage checks include computed values surviving SIGKILL.
The full upstream case.sql remains unsupported and is not counted as a pass.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire'
nix-shell --run 'make test && make lint && make test-upstream'
```

The first command passed the transaction and 15-case storage suites, including
the new recovery case. After result-label and bare-column parsing corrections,
the second command passed all 99 statements, the transaction and label scripts,
and 12 wire cases. Unit checks total nine Rust tests and six bootstrap tests.
All three commands exited 0. The final unchanged boolean run passed at
`evidence/runs/1795877154858054216-1308635-squeal/`, preserving the 1/235 score.

Pagination slice: 70 independent statements and the persistent transaction script
match PostgreSQL's exit status, stdout and stderr exactly. Unit checks assert
count-error SQLSTATEs, retained empty-result schema and resource bounds. See
[pagination behavior and upstream blockers](PAGINATION.md).

```sh
nix-shell --run 'make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

This command exited 0. Eight Rust tests, six bootstrap tests, eleven wire cases,
seven transaction cases and fourteen storage cases passed. The unchanged boolean
test passed at `evidence/runs/1795823202242492330-13981-squeal/`; no new whole-test
pass is claimed for the pagination subset. Upstream limit.sql remains unsupported
and was not run as a standalone scored test.

Storage slice: `make test-storage` covers 14 real-process cases, including nine
crash boundaries and three injected I/O failures. Acknowledged rows and schema
survive SIGKILL; uncommitted changes disappear. Corruption, unsafe storage paths,
unknown versions and simultaneous ownership fail startup. An I/O failure blocks
further queries across the data directory. See [storage contract](STORAGE.md).
The final storage checks below exited 0. The unchanged boolean test passed with
durable storage at `evidence/runs/1795815087088292454-3963760-squeal/`, still 1/235.
Wire, transaction and differential suites also passed during this slice.

```sh
nix-shell --run 'cargo fmt && make test && make lint && cargo clippy --all-targets --features fault-injection -- -D warnings && make test-storage && make test-upstream'
nix-shell --run 'make bench-storage'
```

The release measurement is recorded in
[004-storage-smoke.json](../evidence/milestones/004-storage-smoke.json).
Full-catalog records intentionally impose growing write amplification. The
measurement counts format bytes, not device writes, and provides no production
throughput or power-loss guarantee.

Transaction slice: `make test-transactions` passes seven real-TCP cases for
rollback, catalog changes, failed transactions, blocking readers, disconnect
cleanup, warnings and unsupported forms. The persistent-session transaction
script in `make test-sql` matches PostgreSQL's exit status, stdout and stderr.
The unchanged boolean test passed again at
`evidence/runs/1795804187825406454-3641400-squeal/`.

The unchanged upstream transactions file was attempted at
`evidence/runs/1795804052701641164-3637076-squeal/` and failed. It is explicitly
classified as a diagnostic with missing prerequisites, not an exact score.
See [transaction semantics and blockers](TRANSACTIONS.md).

```sh
nix-shell --run 'make test && make lint && make test-wire && make test-sql'
nix-shell --run 'make test-transactions'
nix-shell --run 'make test-upstream'
```

The earlier SQL/transaction baseline had seven Rust tests, six bootstrap tests
and eleven wire integration tests. Its twenty-nine independent SQL statements matched real PostgreSQL's exit status,
stdout and stderr exactly. Checks cover the full boolean truth table, runtime
short-circuiting, NULL input validation, aliases, different table names and values,
quoted identifiers, cross joins, sorting, cross-session visibility and failed
multi-row inserts leaving the table unchanged. Formatting and Clippy pass.

The complete unchanged upstream boolean file passed through unmodified pg_regress
and psql. Squeal starts empty postgres and regression catalogs and the driver uses
--use-existing. No fixture tables or query results are injected. Boolean was
independently audited as not requiring test_setup, external data or C helpers.

Reports include the server executable hash, engine revision, source pin, selected
and full-suite counts, explicit database provisioning and storage mode. Earlier
milestones used volatile catalogs; slice 004 regression runs use durable storage.
Session settings reflect pg_regress's own overrides, including Los Angeles time,
Postgres/MDY dates and postgres_verbose intervals.

## Earlier milestones

Runner merged as `6d910f9`; wire-session server merged as `bfa0d87`.
The runner's twelve fault cases cover startup failure, missing executables,
wrong versions, modified fixtures, output mismatches, refused connections,
timeouts, crashes and SIGTERM. The original 235-test reference baseline passed.
The wire suite checks psql, protocol negotiation, malformed frames, connection
limits, independent sessions and SQL error recovery.

## Limits

See [SQL subset](SQL-SUBSET.md), [wire scope](WIRE-PROTOCOL.md),
[transaction scope](TRANSACTIONS.md), [storage scope](STORAGE.md) and
[dependency audit](DEPENDENCIES.md). The other 233 tests have no qualified Squeal pass. All 235 were attempted in
the full diagnostic, where failed prerequisites prevent independent conclusions
about most mismatches. Conservative prerequisites preserve earlier schedule stages; minimal
standalone prerequisites for those tests are not claimed. PostgreSQL C-module
compatibility is unsupported.

Every scored run compares regression fixtures directly with the checksum-pinned
archive. Compiled tool hashes are recorded, but this does not establish every
instruction's build provenance. Nixpkgs is not pinned. The upstream-pass score
says nothing about crash recovery, production safety or general SQL compatibility.

The [Discourse demo audit](DISCOURSE-DEMO.md) records concrete source-level gaps
and a query-capture plan. No application boot or CVE audit has been performed;
there is no evidence-based calendar estimate for that demo yet.
