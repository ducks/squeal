Current evidence: [011a reference capture](DISCOURSE-CAPTURE.md) completed on
2026-12-02. The static observations below are historical; actual Squeal application
replay remains unqualified.

# Read-only Discourse workload audit

Follow-up audit 2026-12-02: 007i adapter qualification now passes. No actual
Discourse capture/import/replay evidence exists yet; 011a is next. The current
local Discourse checkout is clean at 87582d15342a6ee58913d4e36f2a4ed78e890718,
superseding the older checkout observation below. A dedicated capture must
still pin its own revision and plugin set. Current source shows further type,
DDL and model-introspection gaps, but actual boot/request traces should rank
them before implementation. The 2026-11-29 audit below remains historical.

Audited 2026-11-29. Target: real Discourse boot and anonymous category, topic and
post browsing against Squeal. Read-only describes the visitor experience, not a
license to discard internal writes. This audit did not boot an application,
start containers, query an application database or collect user content.

## Observed checkout and runtime

The local Discourse checkout is `~/discourse/discourse` at
`089c685aaea75328943b822f900ce374cca694b5`. It has unrelated plugin-installation
work, including a modified routes file. Preserve that work. A capture environment
must record its own exact clean revision instead of assuming this workspace is
the final application baseline.

| Component | Lockfile/declaration | Observed host runtime |
| --- | --- | --- |
| Ruby | Gemfile `~> 4.0.0`; lockfile `4.0.7` | `4.0.9` |
| pg | `1.7.0` platform gems | `1.7.0` |
| ActiveRecord | `8.1.4.1` | `8.1.4.1` |
| libpq | Not established by the app lockfile | `180006` (18.6) |
| Bundler | `4.0.23` in lockfile | Not separately measured |

The runtime values came from loading pg and ActiveRecord, without loading Rails
or establishing a database connection:

```sh
cd ~/discourse/discourse
~/discourse/bin/discourse-env bundle exec ruby -rpg -ractive_record -e 'puts RUBY_VERSION; puts PG::VERSION; puts PG.library_version; puts ActiveRecord::VERSION::STRING'
```

The wrapper is an executable script, not a shell function. It derives the Ruby
binary from the installed digest extension's library linkage, sets the canonical
`.gems` paths and clears stale Bundler path overrides. An isolated pg probe can
use `~/discourse/bin/discourse-env ruby -rpg /absolute/path/to/probe.rb` from the
Squeal directory. That reuse is a measured local prerequisite, not a reproducible
toolchain pin. The app client's observed libpq differs from Squeal's pinned 18.7
reference tools; report both rather than silently substituting one for the other.

## Client and boot dependencies visible in source

ActiveRecord's installed postgresql_adapter.rb configures client encoding,
client_min_messages, search_path, standard_conforming_strings, intervalstyle and
timezone. It installs type encoders/decoders and queries PostgreSQL type catalogs.
Its database_statements.rb uses simple async_exec for unbound statements,
exec_params for bound statements, and prepared execution for prepared queries.
Consequently, disabling prepared statements alone does not eliminate the extended
protocol requirement. A successful isolated pg SELECT is an earlier checkpoint
than successful ActiveRecord initialization.

These are source observations, not a measured minimal boot query inventory.
No SET statement may be accepted as a no-op merely to pass adapter initialization;
session semantics and catalog identities must be implemented explicitly.

## Trace mechanism and its limits

`config/initializers/000-trace_pg_connections.rb` enables per-connection libpq
traces with `TRACE_PG_CONNECTIONS=1`, writing
`tmp/pgtrace/<pid>_<connection-object-id>.txt`. It invokes trace after connection
initialization, so it does not establish startup/authentication traffic coverage.
The connection close wrapper deletes its trace file on graceful close. Capture
copies while connections are alive, and retain PostgreSQL server logs to cover
short-lived connections and SQL omitted from a late trace copy. SQL logs alone
do not capture wire parameter format codes or all protocol lifecycle events.

Use a dedicated synthetic dataset. Trace files can contain query parameters,
credentials in application SQL, and returned content; do not enable this on an
existing populated test site or commit raw traces without reviewing them.

## Local environment inventory

Read-only `~/discourse/dv/dv list` found 60 containers. The currently selected
environment is `hh-walk`, unrelated to this work. Relevant-looking names include
running `rs-parity-20261121` on localhost:3042, and stopped `rs-ref-a` through
`rs-ref-d`, `rs-parity`, `rs-backup`, and `rs-browse`. Names do not establish their
schema, contents, runtime versions or suitability. No environment was selected,
started, reset or modified. Other running projects include quote-guardian and
pdx-theme; leave them alone.

Prefer a dedicated capture environment with an explicit name. dv's reset command
stops services, resets development/test databases and runs migrations and seeds;
it is not an innocuous prerequisite inspection command. Do not run it against an
existing environment to obtain this fixture.

## Reproducible next steps

1. Pin a clean Discourse revision and record its lockfile digest, loaded plugin
   list, Ruby/pg/ActiveRecord/libpq versions, PostgreSQL version and Redis version.
   Create a dedicated local environment without changing the current dv selection.
   Make plugin selection explicit; do not infer that all extensions in the local
   plugin-bearing structure.sql are mandatory for a minimal core forum.
2. Generate a deterministic synthetic forum using Discourse's real creation paths:
   a small fixed user set, two public categories, several topics and replies.
   Record generated IDs and table row counts. Include a restricted category/topic
   as a visibility control that anonymous requests must not expose. Keep all
   tables within Squeal's stated limits; do not silently truncate application data.
3. Enable Discourse's own persistent user read-only mode in this isolated fixture
   using `Discourse.enable_readonly_mode(Discourse::USER_READONLY_MODE_KEY)`.
   Source in lib/discourse.rb shows this key is non-expiring by default and stored
   in Redis. Record the mode and background-process configuration. It does not
   prove that boot, counters or background work issue no database writes.
4. Against reference PostgreSQL, capture a cold application boot followed by
   anonymous GETs for `/categories.json`, `/latest.json`, a seeded
   `/t/<topic-id>.json` and `/posts/<post-id>.json`, plus corresponding HTML pages.
   Repeat requests with warm caches and include the forbidden fixture URLs.
   Record status, redirects, visible IDs/content hashes and timing. These route
   shapes are visible in config/routes.rb; no successful requests are claimed yet.
5. Save traces before application shutdown, along with server SQL logs and
   application logs. Separate boot, each request, warm-cache repeats and background
   work. Inventory SQL, parameter OIDs/formats, result OIDs, transaction boundaries,
   catalog reads, SET/SHOW statements and writes. Add an explicit startup protocol
   capture or real-client startup test because the initializer starts tracing late.
6. Build a versioned replay fixture with original SQL and parameter values/types,
   schema/import requirements and reference outcomes. Import through a supported
   logical interface, not PostgreSQL physical files. Document every adaptation;
   application replay results are separate from unchanged upstream test counts.
7. Run the same actual Discourse endpoints against Squeal, preserving the fixture,
   read-only mode, plugin/configuration choices and visibility assertions. Success
   requires real protocol, SQL and internal-write semantics, then restart/recovery
   checks. A custom reader or fixture-specific response path does not meet this gate.

The immediate useful implementation gate is real pg extended-query lifecycle and
parameter behavior, followed by the measured ActiveRecord initialization sequence.
The minimum schema, SQL and catalog requirements for actual Discourse boot remain
unmeasured until the dedicated capture above is run.
