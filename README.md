# Squeal

A relational database in Rust. Going the whole hog.

Squeal will be an independent engine targeting PostgreSQL behavior. PostgreSQL
is the reference implementation and test source, not the execution backend.

**Current state: Squeal passes the complete unchanged upstream `boolean` and `comments`
tests, 2 of 235 scheduled tests. Tables, inserts, filters, cross joins and boolean/NULL
expressions and serialized transactions work. With `--data-dir`, committed rows
and schema survive process crashes using synced WAL and checkpoints. The separate reference
PostgreSQL server passes all 235 tests.**

The initial compatibility target is PostgreSQL **18.7**, pinned in
[upstream.toml](upstream.toml). This is a deliberate fixed baseline, not a claim
to target the latest PostgreSQL release. Version changes require an explicit
compatibility review.

## Start here

The unchanged ActiveRecord adapter now initializes through real
[type catalog relations](docs/TYPE-CATALOGS.md), reads typed table rows, reuses
prepared statements, commits, rolls back and recovers from failed transactions.
See [adapter qualification](docs/ADAPTER-OPERATIONS.md) for its tested scope.
The [reference Discourse capture](docs/DISCOURSE-CAPTURE.md) now passes 50 HTTP
visibility checks against PostgreSQL. The [snapshot audit](docs/DISCOURSE-IMPORT.md)
accounts for all 401 tables and 6,302 rows, including the two captured cache
inserts. The [reference restore](docs/DISCOURSE-RESTORE.md) now matches the full
dump and live table counts. Next is implementing the measured import gaps.
The first engine slice adds [smallint](docs/SMALLINT.md): stored signed 16-bit
values, casts, type discovery and text/binary protocol support.
[Varchar](docs/VARCHAR.md) adds bounded Unicode character lengths, assignment
checks, explicit truncating casts and length metadata for another captured type.
[Timestamp](docs/TIMESTAMP.md) adds exact microseconds, precision, session formatting,
and text/binary values for the next captured type.
[Double precision](docs/FLOAT8.md) adds IEEE floating-point storage, PostgreSQL
ordering and casts, and session-controlled text output.
[Relation qualification](docs/RELATION-NAMESPACES.md) resolves public tables and
implemented pg_catalog relations without conflating quoted identifiers.
[Text COPY input](docs/COPY-TEXT.md) receives bounded, typed batches through the
normal PostgreSQL protocol and commits them atomically.
[Bytea](docs/BYTEA.md) adds byte-exact binary values, text encodings and integer
casts for another type returned by the captured workload.
[Inet](docs/INET.md) preserves IPv4/IPv6 addresses and masks through typed
comparisons, text/binary codecs, COPY and recovery.
[JSON](docs/JSON.md) preserves validated original JSON text through typed rows,
wire formats, COPY and recovery, with explicit guards for absent JSON operators.
[Typed arrays](docs/ARRAYS.md) preserve dimensions, bounds and NULL elements for
int4, int8, text, varchar and inet arrays, including protocol and adapter support.
[JSONB](docs/JSONB.md) adds canonical objects, exact decimal numbers, typed
comparison, binary codecs and durable recovery with real ActiveRecord binds.
[NOT NULL constraints](docs/NOT-NULL.md) enforce required columns atomically
across INSERT, prepared parameters, COPY and durable recovery.
[Literal defaults](docs/COLUMN-DEFAULTS.md) fill omitted INSERT/COPY columns and
explicit DEFAULT fields while preserving deferred conversion errors.
[Sequence definitions](docs/SEQUENCES.md) add transactional CREATE/DROP and durable
metadata. [Direct sequence calls](docs/SEQUENCE-VALUES.md) add nextval, setval,
currval and lastval with durable allocations that survive rollback.
[Sequence defaults](docs/SEQUENCE-DEFAULTS.md) generate INSERT column values through
the same allocator; dump regclass casts and general volatile expressions remain
separate work.
Discourse boot against Squeal and model introspection are not qualified yet.
LEFT [OUTER] JOIN is also implemented, including typed NULL rows for unmatched
inputs. See [join behavior and limits](docs/JOINS.md).
The [OID type](docs/OID.md) now provides unsigned catalog identifiers with
PostgreSQL-compatible metadata and encodings.
The [name type](docs/NAME.md) adds catalog names with their own length and input
rules.
Internal ["char" bytes](docs/INTERNAL-CHAR.md) provide correctly typed catalog flags.
The [regproc type](docs/REGPROC.md) resolves procedure names through the executable
[function inventory](docs/FUNCTIONS.md).
Callable [type input routines](docs/TYPE-INPUT.md) and their cstring arguments now
provide the identities needed for catalog input-function metadata.

- [Project specification](.arf/SPEC.md)
- [Implementation slices](.arf/ROADMAP.md)
- [Compatibility and evidence rules](docs/COMPATIBILITY.md)
- [Upstream source references](docs/UPSTREAM.md)

`.arf/` is a normal directory tracked alongside the implementation. It is not
an orphan branch or worktree. The TOML records follow the local ARF format;
`arf spec list` and `arf spec show 000-regression-runner` can read them directly.
Do not run `arf init` or `arf sync` here: those commands use ARF's separate-branch
storage model.

## Development

```bash
nix-shell
make check
make fetch-upstream
make build-reference
make test
make lint
make test-reference
make test-wire
make test-extended-wire
make test-named-wire
make test-sql
make test-transactions
make test-storage
make test-upstream
cargo run -- run --engine reference --profile boolean
```

`make check` validates the specifications and their dependency graph.
`make fetch-upstream` downloads, checksums, and extracts the reference source
under `.cache/`. It does not build PostgreSQL, start a server, or run SQL.
Python is used for build tooling and integration checks through the Nix shell.
The compatibility runner is Rust; the planned database is also Rust.

`make build-reference` builds the pinned upstream tools locally with two jobs.
Runs own an isolated loopback server and data directory, ignore ambient libpq
connection settings, and retain logs, diffs and a JSON report in `evidence/runs/`.
The runner checks a build manifest and compares the regression fixture tree
directly with the checksum-pinned source archive before execution. `--negative-control`
deliberately changes a disposable expected-output copy and must fail.
`--profile core` selects the entire schedule, verified against the reference server.
Run commands from this repository root. The first implementation targets Linux.

Run the development server with `cargo run --bin squeal -- --listen 127.0.0.1:55432`.
Connect using `.cache/reference/install/bin/psql -X -h 127.0.0.1 -p 55432 -U tester -d postgres`.
Only loopback connections and development trust authentication are supported.
Simple queries and bounded named/unnamed extended queries work. See
[wire-session scope](docs/WIRE-PROTOCOL.md).

Full-suite diagnostics use `--profile core-diagnostic`. Reports keep raw output
matches separate from passes whose prerequisites succeeded; see
[report fields and bounded invocation](docs/COMPATIBILITY-REPORTING.md).

Completed milestone: **002-first-upstream-pass**, with [recorded clean-revision evidence](evidence/milestones/002-boolean.json).
**003-transactions** is also complete: [transaction semantics](docs/TRANSACTIONS.md).
**004-durable-storage** adds [versioned storage and recovery](docs/STORAGE.md).
Pass `--data-dir PATH` to persist data; without it, operation remains volatile.
**005a-select-pagination** adds [LIMIT/OFFSET](docs/PAGINATION.md), with
PostgreSQL differential checks for count semantics and evaluation order.
**005b-coalesce** adds [typed NULL fallbacks](docs/COALESCE.md) with lazy evaluation.
**005c-null-comparison-expressions** adds [NULLIF](docs/NULLIF.md) and
[GREATEST/LEAST](docs/MINMAX.md), preserving their distinct type and evaluation rules.
**005d-inner-joins** adds [explicit INNER JOIN ON](docs/JOINS.md), with bounded
execution and operand-local predicate scope.
**005e-order-by-output** adds [ordering by output names and positions](docs/ORDERING.md).
**005f-select-distinct** adds [whole-row duplicate elimination](docs/DISTINCT.md).
**005g-searched-case** adds [typed conditional expressions](docs/CASE.md).
See the [SQL subset](docs/SQL-SUBSET.md)
for supported behavior, execution limits and remaining gaps.

The client protocol has a [SELECT prepare/describe boundary](docs/SELECT-PREPARATION.md)
and [typed parameters](docs/PARAMETERS.md). These now support
[extended queries](docs/EXTENDED-PROTOCOL.md), including real Ruby
`pg.exec_params`, text/binary values and synchronization/error recovery.
[Named preparation and portals](docs/NAMED-STATEMENTS.md) also support
`pg.prepare`/`exec_prepared`, bounded Bind snapshots and schema revalidation.
The variable-parameter path also supports [type inference](docs/PARAMETER-INFERENCE.md)
for the existing SELECT expression subset. The ordered remaining client and
read-only Discourse gates are tracked in [.arf/ROADMAP.md](.arf/ROADMAP.md).
The same separation now covers [INSERT and utility preparation](docs/WRITE-PREPARATION.md),
including assignment inference and atomic execution.
Session ownership now also supports [implicit extended transaction cycles](docs/EXTENDED-TRANSACTIONS.md)
including Sync publication and explicit-block promotion through the wire protocol.

## Scope

The next application milestone is a small **read-only Discourse instance**,
preceded by real Ruby/ActiveRecord client checks and a reproducible application
workload. See [demo gates](docs/DISCOURSE-DEMO.md). This is not operational yet.
The import work now includes [date values](docs/DATE.md), with PostgreSQL
comparisons, real adapter checks and durable recovery.

Releases follow [Date-Ver](docs/VERSIONING.md), using UTC dates rather than
semantic versioning. Implementation merges do not automatically cut releases.

Compatibility and correctness are separate obligations. Matching regression
output does not establish transaction isolation, crash recovery, operational
safety, extension compatibility, or PostgreSQL data-directory compatibility.
Those require their own tests and explicit scope statements.

No production deployment, package publication, or name-availability claim is
part of this bootstrap. PostgreSQL source remains under its upstream license;
retain its notices if any code or fixtures are redistributed. Squeal's own
license has not yet been selected.
