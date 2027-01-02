# Squeal

A relational database in Rust. Going the whole hog.

Squeal is an independent engine working toward PostgreSQL compatibility. It speaks
the PostgreSQL wire protocol and runs its own parser, executor and storage engine.
PostgreSQL is the behavioral reference and test source, not the execution backend.

[Chromium can browse a restored Discourse fixture](docs/BROWSER-TOPICS.md)
through Rails backed by Squeal. The anonymous smoke test follows all three
links from the latest list and checks five rendered posts. The development
setup uses newer dependencies and disables plugins. The engine has no
Discourse-specific query handling.

**Experimental, local development only.** Squeal currently accepts loopback
connections with trust authentication, serializes transactions behind a database
lock, and supports a bounded SQL subset. It is not a drop-in replacement for
PostgreSQL or ready for production data.

The [unchanged Discourse dump](docs/FOREIGN-KEYS.md) restores successfully.
It creates 401 tables and one view, imports 6,302 rows, adds
all 379 primary keys and creates [all 904 explicit indexes](docs/INDEX-REPLAY.md).
These include 339 [unique indexes](docs/UNIQUE-INDEXES.md),
553 [ordinary btree indexes](docs/BTREE-INDEXES.md),
four [GIN array indexes](docs/GIN-ARRAY-INDEXES.md),
six [tsvector GIN indexes](docs/GIN-TSVECTOR.md)
and two [timestamp BRIN indexes](docs/BRIN-TIMESTAMPS.md).
Ordinary indexes support [partial predicates](docs/PARTIAL-BTREE-INDEXES.md),
[key ordering](docs/BTREE-KEY-ORDER.md) and [INCLUDE columns](docs/BTREE-INCLUDE.md).
[Partial unique indexes](docs/PARTIAL-UNIQUE-INDEXES.md) enforce keys on matching rows.
[Unique lower keys](docs/LOWER-UNIQUE-KEYS.md) support text and varchar.
[Date keys](docs/DATE-BTREE-KEYS.md) and [text casts in predicates](docs/INDEX-PREDICATE-TEXT.md)
are supported, along with [floating-point keys](docs/FLOAT-BTREE-KEYS.md).
[Unique md5 keys](docs/MD5-UNIQUE-KEYS.md) support text and varchar columns.
[Daily unique keys](docs/DATE-UNIQUE-KEYS.md) and
[ordinary lower keys](docs/LOWER-ORDINARY-KEYS.md) are supported.
The dump also uses [JSONB expression keys](docs/EXPRESSION-BTREE-KEYS.md),
[text prefixes](docs/LEFT-BTREE-KEYS.md) and
[integer COALESCE keys](docs/COALESCE-UNIQUE-KEYS.md).
All five [row triggers](docs/TRIGGER-ATTACHMENTS.md) and
[32 foreign keys](docs/FOREIGN-KEYS.md) apply. INSERT and COPY enforce
these constraints. Single-table [UPDATE](docs/UPDATE.md) and
[DELETE](docs/DELETE.md) support WHERE, parameters and RETURNING.
[Row changes](docs/ROW-MUTATIONS.md) rewrite the table. Deletes requiring
CASCADE or SET NULL fail explicitly.

[Durable primary keys](docs/PRIMARY-KEYS.md) enforce uniqueness and NOT NULL
through INSERT, COPY, transactions and recovery.
[Durable view integration](docs/DURABLE-VIEWS.md)
is qualified within its bounded scope: definition DDL, native reads and joins,
volatile evaluation, partial results, snapshots and publication recovery.
The [view contract](docs/VIEW-CONTRACT.md) records the reference and
[acceptance evidence](evidence/milestones/011b84-durable-views.json) records the checks.

## What works

- [Recursive queries](docs/RECURSIVE-CTE.md) traverse categories.
  [IS DISTINCT FROM](docs/DISTINCT-FROM.md) compares nullable IDs.
  [Integer MIN](docs/TOPIC-LINKS.md) aggregates grouped topic links.
- [Interval epoch extraction](docs/INTERVAL-EPOCH.md) and decimal division
  compute post ages. [Random ordering](docs/RANDOM-ORDER.md) samples suggested topics.
- [COUNT](docs/COUNT.md) counts rows and non-NULL expressions.
  [Integer MAX](docs/INTEGER-MAX.md) preserves the input width. Both support filtered and grouped queries.
- [Tag visibility](docs/TAG-VISIBILITY.md) uses [IN and NOT IN subqueries](docs/IN-SUBQUERIES.md)
  and [derived tables](docs/DERIVED-TABLES.md).
- [Tag counts and assignments](docs/TAG-COUNTS.md) use [UNION](docs/UNION.md),
  [GROUP BY](docs/GROUP-BY.md) and [integer SUM](docs/SUM.md).
- [Wider bounded joins](docs/WIDE-JOIN-SOURCES.md): 512 source columns with
  existing output/payload limits. The captured badge_posts SELECT matches
  PostgreSQL rows and output types through restart, including plain native views.

- [ARRAY constructors](docs/ARRAY-CONSTRUCTORS.md): inferred and explicitly
  cast elements, nested dimensions, parameters and normal typed array storage.

- [Scalar-array comparisons](docs/SCALAR-ARRAY-COMPARISONS.md): ANY/SOME/ALL
  over typed arrays, including NULL/empty inputs and prepared parameters.

- [Grouped joins and table aliases](docs/JOINS.md): parenthesized inner/left
  join trees, implicit aliases and bounded nesting.

- [Table and column comments](docs/RELATION-COMMENTS.md): identity-bound
  descriptions, transactional replacement/removal, drop cleanup and recovery.
  View and view-column comments are also implemented on the active view slice.

- [Default storage settings](docs/DEFAULT-STORAGE-SETTINGS.md): transactional
  database-local placement defaults and native heap row storage.

- [Durable trigger functions](docs/TRIGGER-FUNCTIONS.md): transactional native
  definitions, replacement, allocated identities, deferred body validation and
  recovery. Unchanged strict restore creates all eight functions. The row
  writer enforces attached triggers on INSERT and COPY. UPDATE remains unsupported.

- [Native vector installation](docs/VECTOR.md): transactional vector/halfvec
  types and input functions, allocated identities, comments and recovery.

- [Native unaccent](docs/UNACCENT.md): executable default-dictionary text
  transformation, durable extension/function identities, comments and recovery.

- [Native pg_trgm scalars](docs/PG-TRGM.md): durable extension registration,
  show_trgm, similarity and similarity_dist, catalog comments and prepared
  execution. The unchanged dump passes this extension.

- [Real / float4 values](docs/FLOAT4.md): distinct binary32 storage, OID 700,
  four-byte wire values, checked casts and PostgreSQL text formatting. This is
  the result type used by native pg_trgm similarity calls.

- [Native hstore integration](docs/HSTORE.md): transactional public-schema
  installation, catalog identities, typed values, functions/operators, COPY,
  prepared parameters and tested WAL/checkpoint recovery. The unchanged dump
  passes both hstore and pg_trgm.

- [Transactional set_config](docs/SET-CONFIG.md): bounded standalone calls with
  literal or parameter arguments, local scope and reset semantics.

- [UTF-8 client encoding](docs/CLIENT-ENCODING.md): startup and SQL aliases,
  transactional reporting, Unicode round trips and malformed input rejection.

- [Configurable lock waits](docs/LOCK-TIMEOUT.md) and
  [idle transaction expiration](docs/IDLE-TRANSACTION-TIMEOUT.md), with explicit
  timer scope and protocol/recovery checks.

- [Bounded catalogs](docs/CATALOG-CAPACITY.md): all 768 captured Discourse
  tables/sequences and 6,302 rows coexist and match PostgreSQL through restart.
  Remaining dump objects and application boot are separate gates.

- [Native half-precision vectors](docs/HALFVEC.md): finite halfvec values,
  dimension modifiers, text/binary codecs, defaults and COPY.

- [Catalog-backed enums](docs/ENUMS.md): declared-order values, durable type
  identities, prepared parameters, defaults and COPY.

- [Integer ranges](docs/INT4RANGE.md): canonical bounds, comparison, binary codecs,
  defaults, COPY and durable storage. The unchanged upstream
  [rangetypes script](docs/COMPATIBILITY-REPORTING.md#range-verification)
  also covers user-defined ranges and polymorphic functions. The unchanged
  [multirangetypes script](docs/COMPATIBILITY-REPORTING.md#multiranges-488)
  covers companion types, roles, arrays and numeric bounds.

- [Typed UUID values](docs/UUID.md): canonical input/output, binary parameters
  and results, comparison, defaults and durable storage, including
  [secure version-4 generation](docs/RANDOM-UUID.md) and per-row defaults.

- [Typed search vectors](docs/TSVECTOR.md): lexemes, positions and weights,
  typed input/output, comparison, COPY and durable storage.

- Tables, typed rows, INSERT, text COPY, filters, joins, ordering and a growing
  [SQL subset](docs/SQL-SUBSET.md).
- [Transactions](docs/TRANSACTIONS.md), atomic writes, rollback and failed-session
  recovery. [Synced WAL and checkpoints](docs/STORAGE.md) preserve committed data
  across tested process crashes.
- PostgreSQL clients using simple queries, typed parameters,
  [prepared statements and portals](docs/NAMED-STATEMENTS.md).
- The unchanged Ruby `pg` driver and ActiveRecord PostgreSQL adapter: typed reads,
  prepared writes, transactions and recovery from errors. See
  [adapter qualification](docs/ADAPTER-OPERATIONS.md).
- [Durable relation identities](docs/RELATION-IDENTITIES.md) for real tables and
  sequences, including rollback-safe reservations, migration and exhaustion checks.
- [Catalog-aware regclass](docs/REGCLASS.md) casts and stored references, with
  text/binary client values and explicit sequence/default integration.
- [Named NOT NULL constraints](docs/NAMED-NOT-NULL.md), including generated names,
  collision rules, atomic enforcement and legacy metadata migration.
- [Timezone-aware timestamps](docs/TIMESTAMPTZ.md), including UTC/Los Angeles
  conversion, prepared parameters, binary codecs and durable bounded instants.
- [Transaction timestamps](docs/CURRENT-TIMESTAMP.md): CURRENT_TIMESTAMP and now(),
  including durable defaults evaluated in the inserting transaction.
- [Exact finite numerics](docs/NUMERIC.md), including decimal defaults, preserved
  scale, [precision/signed scale](docs/NUMERIC-TYPMODS.md), numeric rounding and
  conversion to double precision.
- [Named CHECK constraints](docs/CHECK-CONSTRAINTS.md), enforced on INSERT/COPY
  and revalidated during recovery.
- [Sequence ownership](docs/SEQUENCE-OWNERSHIP.md), including transactional owner
  deletion, detach/retarget, surviving dependencies and recovery.
- [Post-creation defaults](docs/ALTER-DEFAULTS.md) through ALTER TABLE, including
  atomic replacement, removal, sequence dependencies and durable rollback.
- [Sequence-backed defaults](docs/SEQUENCE-DEFAULTS.md), including generated IDs
  through ActiveRecord. Failed inserts leave their rows unpublished while consumed
  sequence values stay consumed.

[Discourse boot replay](docs/DISCOURSE-BOOT-REPLAY.md) verifies all 401 table
counts after restart. ActiveRecord discovers tables through pg_class and
current_schemas. [Column discovery](docs/COLUMN-CATALOGS.md) returns all
3,716 column names in dump order. The first captured connection executes all 25 queries,
with four [type discovery](docs/TYPE-DISCOVERY.md) differences. ActiveRecord also verifies
[all 379 primary keys](docs/INDEX-CATALOG.md). A development instance
boots with updated dependencies and plugins disabled. The [Rack smoke test](docs/TOPIC-LINKS.md)
retrieves the latest list and all three listed topics, including five posts.
A [Chromium write probe](docs/DISCOURSE-REPLY.md) signs in and posts a reply
that survives reload and Squeal restart. ActiveRecord discovers indexes
[directly from Squeal](docs/INDEX-CATALOG.md#live-index-definitions).
The probe checks signed-in topic tags, private message tracking and
reading times. It verifies the updated member and new reply search
indexes after restart. The signed-in [user search](docs/QUERY-MATCH.md)
finds the member by prefix. The probe also ranks the recovered reply
through SQL. [Grouped topic search](docs/TOPIC-RANKING.md) finds the
reply by body text. Chromium verifies [quoted phrases](docs/DISCOURSE-PHRASES.md)
and opens the matching reply.

## Evidence, not just command tags

The reference target is **PostgreSQL 18.7**, fixed in [upstream.toml](upstream.toml).
The source archive, checksums and regression fixtures are pinned. This is a
deliberate compatibility baseline, not a claim to target the latest release.

| Check | Recorded result |
| --- | --- |
| Complete, unchanged upstream regression files | [**153/235**](evidence/milestones/1455-upstream-types.json) in memory. `test_setup`, `boolean`, `char`, `name`, `varchar`, `text`, `int2`, `int4`, `int8`, `oid`, `float4`, `float8`, `bit`, `numeric`, `txid`, `uuid`, `enum`, `money`, `rangetypes`, `pg_lsn`, `regproc`, `strings`, `md5`, `numerology`, `point`, `lseg`, `line`, `box`, `path`, `polygon`, `circle`, `date`, `time`, `timetz`, `timestamp`, `timestamptz`, `interval`, `inet`, `macaddr`, `macaddr8`, `multirangetypes`, `geometry`, `horology`, `tstypes`, `regex`, `type_sanity`, `opr_sanity`, `misc_sanity`, `comments`, `expressions`, `unicode`, `xid`, `mvcc`, `database`, `stats_import`, `encoding`, `euc_kr`, `copy`, `copyselect`, `copydml`, `copyencoding`, `insert`, `insert_conflict`, `create_function_c`, `create_misc`, `create_operator`, `create_procedure`, `create_type`, `create_schema`, `create_index`, `create_index_spgist`, `index_including`, `index_including_gist`, `create_aggregate`, `create_cast`, `select`, `typed_table`, `drop_if_exists`, `roleattributes`, `hash_func`, `errors`, `infinite_recurse`, `sanity_check`, `select_into`, `select_distinct`, `select_distinct_on`, `select_implicit`, `select_having`, `case`, `random`, `btree_index`, `hash_index`, `delete`, `namespace`, `brin`, `gin`, `gist`, `spgist`, `init_privs`, `security_label`, `lock`, `replica_identity`, `tablesample`, `drop_operator`, `password`, `brin_bloom`, `brin_multi`, `create_table_like`, `alter_operator`, `misc`, `async`, `dbsize`, `sysviews`, `tsrf`, `tid`, `tidscan`, `tidrangescan`, `collate.utf8`, `create_role`, `psql_crosstab`, `psql_pipeline`, `amutils`, `write_parallel`, `vacuum_parallel`, `maintain_every`, `portals_p2`, `portals_inflight`, `dependency`, `bitmapops`, `combocid`, `tsdicts`, `xmlmap`, `functional_deps`, `advisory_lock`, `indirect_toast`, `json_encoding`, `jsonpath`, `jsonpath_encoding`, `plancache`, `limit`, `prepare`, `truncate`, `largeobject`, `reloptions`, `hash_part`, `partition_info`, `tuplesort`, `predicate`, `numa`, `compression`, `compression_pglz`, `oidjoins`, `event_trigger_login` |
| PostgreSQL contrib, scored separately | [btree_gin](docs/SCALAR-GIN.md) passed 28/30 unchanged files |
| Separate PostgreSQL reference server | 235/235 upstream files |
| SQL differential comparisons | 2,108 statements matched PostgreSQL |
| Rust / Python unit tests | 512 / 26 passed |
| Storage and crash-recovery tests | 205 passed |
| Real ActiveRecord operations | Reference and Squeal outcomes matched |

These measure different things. A differential statement is not an upstream test
file, and a SQL match does not prove durability. The full in-memory schedule and remaining gaps are documented in the
[compatibility report](docs/COMPATIBILITY-REPORTING.md). See the
[completed slice evidence](evidence/milestones/011b77-relation-comments.json),
[active view qualification](docs/DURABLE-VIEWS.md),
[compatibility rules](docs/COMPATIBILITY.md) and [roadmap](.arf/ROADMAP.md).

The [PostgreSQL speed comparison](docs/POSTGRES-BENCHMARK.md) records reproducible
warm-read and durable-write measurements at 1,000 and 10,000 rows. PostgreSQL is
faster on these workloads; Squeal uses less resident memory. Performance evidence
is separate from compatibility coverage.
The [read performance pass](docs/READ-PERFORMANCE.md) removes source-row copies
and records median read speedups of 1.4x to 3.6x across these workloads in a
fresh balanced before/after comparison.
The [write performance pass](docs/WRITE-PERFORMANCE.md) shares unchanged rows
and removes repeated INSERT budget scans. Time outside COMMIT improved by
1.3x to 2.1x. [Incremental WAL](docs/INCREMENTAL-WAL.md) then replaces full-catalog
log records with row deltas while retaining full checkpoints and validation.
It cuts WAL bytes by 99.85% in the recorded WAL-only workload and improves
complete durable batch latency by 1.3x to 3.0x in balanced local comparisons.
The subsequent [commit performance pass](docs/COMMIT-VALIDATION-PERFORMANCE.md)
reuses exact-schema row validation and encoded prefix sizes. At 10,000 background
rows, complete batch latency fell another 38% in a fresh paired run, to 1.55x
PostgreSQL's measured latency. Correctness and durability settings are unchanged.
The subsequent [COMMIT phase profile](docs/COMMIT-PHASE-PROFILE.md) separates
ordinary commits from checkpoints. WAL sync accounts for about 89% of the
instrumented ordinary publication window; this measurement changes no sync policy.
The [WAL sync investigation](docs/WAL-SYNC-INVESTIGATION.md) finds no consistent
benefit from changing the sync call alone. The subsequent
[preallocated WAL](docs/PREALLOCATED-WAL.md) implementation cuts 10k COMMIT median
48% and full-batch median 28%, to 1.25x and 1.17x PostgreSQL in the paired run.
New stores retain initialized capacity; existing stores keep their legacy format.

## Try it locally

Linux is the current development target. Squeal requires [Rust 1.86 or later](docs/RUST-LINT.md).
The Nix shell supplies the compiler and build dependencies.

```sh
nix-shell
cargo build --bin squeal
target/debug/squeal --listen 127.0.0.1:55432 --data-dir .cache/demo-data
```

In another terminal, connect with an installed PostgreSQL `psql` client:

```sh
psql -X -h 127.0.0.1 -p 55432 -U tester -d postgres
```

```sql
CREATE SEQUENCE post_ids;
CREATE TABLE posts (id bigint DEFAULT nextval('post_ids'), title text NOT NULL);
INSERT INTO posts (title) VALUES ('Going the whole hog');
SELECT * FROM posts;
```

Omit `--data-dir` for an in-memory database. Data directories use Squeal's own
format, not PostgreSQL's. There is no PostgreSQL data-directory compatibility.

## Development

From the repository root, inside `nix-shell`:

```sh
make lint test
make build-reference
make test-sql
make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions
make test-upstream
```

`make build-reference` downloads and verifies the pinned source, then builds local
PostgreSQL tools under `.cache/reference/install/bin`, including `psql`. Integration
tests start isolated local servers and temporary data directories. Python handles
build tooling and integration checks; the database and compatibility runner are Rust.
The ActiveRecord probe additionally needs Ruby and the gems described in the
[adapter documentation](docs/ADAPTER-OPERATIONS.md).

Specs live alongside the code in [`.arf/`](.arf/SPEC.md). Each implementation slice
records its scope, PostgreSQL sources, checks and remaining gaps. `.arf` is an
ordinary tracked directory; do not run `arf init` or `arf sync` here.

Summarized evidence is committed under `evidence/milestones/`. Raw runs and downloaded
upstream sources are ignored. [Source releases](https://github.com/ducks/squeal/releases)
use [Date-Ver](docs/VERSIONING.md). Build a release with
`cargo build --locked --release --bin squeal` and check its identifier
with `target/release/squeal --version`.

## License

Squeal is licensed under [Apache-2.0](LICENSE). Vendored Ryu code retains its
[Boost license and copyright notices](src/server/sql/float8/LICENSE-BOOST).
Downloaded PostgreSQL sources retain their upstream license.
