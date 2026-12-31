# Squeal specification

Status: reference runner, wire session and first SQL milestone complete.
Reference PostgreSQL passes 235/235 upstream tests. Squeal passes 121/235 unchanged
regression files in memory (evidence/milestones/581-upstream-create-aggregate.json), with explicit serialized transactions and optional
durable storage. Process-crash recovery is tested independently of SQL compatibility.
See evidence/milestones/002-boolean.json, docs/TRANSACTIONS.md and docs/STORAGE.md.

## Product

An independent relational database written in Rust, using PostgreSQL 18.7 as
an executable behavioral reference. The long-term ambition is broad PostgreSQL
SQL compatibility. The initial milestone is one complete, unmodified upstream
regression test passing through upstream pg_regress and psql against Squeal.

PostgreSQL is a server and codebase, not a library we can substitute at link time.
The compatibility boundary is its client protocol and observable SQL behavior.
Do not forward Squeal queries to PostgreSQL, embed another SQL engine, or return
canned answers keyed to regression-test strings. PostgreSQL is allowed only as
a separately identified reference/test process.

## Architectural direction

Start with one Rust binary and ordinary modules: protocol, SQL parser, binder,
typed values, catalog, executor, transactions, storage, and recovery. Split crates
only when there is an actual boundary worth enforcing. Tokio is the intended
network runtime; choose dependencies per slice rather than inventing a framework.

SQL must flow through parsing, name/type resolution, a plan, and execution.
Start with a simple executor and in-memory tables. Unsupported behavior produces
an explicit error; accepted writes and transaction statements must have real
semantics. Do not acknowledge ignored SET statements without defining the scope
and reporting that incompatibility.

Initial networking is loopback-only, plaintext, development trust authentication.
It is not a remotely deployable service. Implement bounded frame parsing,
resource limits, connection cleanup, and cancellation before exposing networking
more broadly. Database users are distinct from operating-system identities.

The first storage implementation can serialize transactions rather than pretend
to offer MVCC. Its concurrency/isolation limitations must be visible. Durable
storage, write-ahead logging, restart recovery, and multi-session isolation have
separate acceptance gates. Do not claim PostgreSQL disk/WAL compatibility.

## Compatibility contracts

- Pin the source archive, checksum, client tools, test sources, expected outputs,
  schedule, locale, timezone, build options, and runner version in each report.
- Count complete upstream test files, not individual successful statements.
- Keep exact upstream passes, adapted tests, differential probes, and engine
  correctness tests in separate report sections.
- Record every scheduled test as passed, failed, blocked, unsupported, or not run.
  Report both selected-test coverage and the full pinned-suite denominator.
- Preserve upstream expected-output selection and dependency ordering. Do not
  strip error details, reorder rows, or normalize outputs to inflate pass counts.
- `pg_regress --use-existing` skips database/role creation in this release.
  The runner must provision equivalent prerequisites and record them. It does
  not bypass fixture SQL or make test dependencies disappear.
- Some tests load PostgreSQL C modules or exercise implementation-specific
  facilities. Mark their blockers; do not silently omit them from the inventory.
- Bootstrap and harness tests against PostgreSQL prove the harness, not Squeal.

## First engine milestone

An unmodified pinned psql connects to Squeal. A selected whole upstream test
runs through unmodified pg_regress and matches upstream expected output.
`boolean` is the first candidate, subject to the dependency audit in slice 000.
It includes tables, inserts, text/integer columns, errors, nulls, expressions,
ordering, and drops; it is not a SELECT-true demonstration.

A milestone report must say whether prerequisite test_setup ran unchanged,
whether the selected file is genuinely standalone, or whether external fixture
provisioning was needed. A partial script or fabricated expected file is not
that milestone. There is no promised pass count before the audit.

## Scope after the first milestone

The next application milestone is actual Discourse serving anonymous categories,
topics and posts from a small synthetic dataset, with visitors in read-only mode.
Qualify real Ruby pg and ActiveRecord first, then capture and replay boot/request
traffic against the reference engine before implementing measured gaps. Internal
application writes still require correct semantics. A custom reader, fabricated
catalogs, ignored statements or fixture-dependent execution cannot satisfy this
milestone. See slice 011 and docs/DISCOURSE-DEMO.md. Broad PostgreSQL parity is
not a prerequisite, and the demo is not a reason to weaken correctness or bounds.

Expand types, DDL/DML, joins, subqueries, aggregates, catalogs, extended protocol,
COPY, indexes, constraints, privileges and concurrency incrementally. Use actual
upstream failures to set priorities. Preserve stable SQLSTATEs and diagnostic
fields as well as displayed messages. Catalog compatibility is intentional API
work, not exposing internal Rust data structures as PostgreSQL catalogs.

Replication, PostgreSQL binary extensions, PL languages, physical backup tools,
logical decoding, wire-auth breadth and full planner parity are separate later
projects. They remain visible gaps, not implied by a SQL compatibility score.

## Change and release discipline

Each slice starts on a fresh feature branch and merges with --no-ff after its
acceptance checks pass. Keep .arf in the ordinary working tree. Record commands,
results and limitations before marking a slice complete. A date-based public
release follows `~/dev/date-ver/DATE-VER.md`: UTC `YYYYMMDD`, dot-separated
same-day sequences or prerelease identifiers. See [versioning policy](../docs/VERSIONING.md).
This is distinct from the unpublished Cargo package's required version format.
The first source release is experimental and intended for local development.
