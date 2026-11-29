# Discourse demo: first dependency audit

## Accepted next milestone

Actual Discourse serving anonymous category, topic and post pages from a small
synthetic dataset is the next application milestone. Visitor read-only mode does
not eliminate internal writes. Those writes must execute correctly, not be ignored.
First qualify the real Ruby pg driver and ActiveRecord; next capture and replay
the application's reference workload; finally boot and exercise Discourse against
Squeal. Keep schema adaptations and disabled optional features explicit. Do not
replace the app with a custom reader to claim this milestone.

The source audit below is historical. COALESCE, DISTINCT, pagination and inner
joins have since been implemented for the documented subset, but no application
boot/request compatibility follows from those features alone.

## Original source inspection

Current follow-up audits: [client protocol](CLIENT-COMPATIBILITY-AUDIT.md) and
[workload capture](DISCOURSE-WORKLOAD-AUDIT.md). Neither audit establishes a
successful ActiveRecord or Discourse boot against Squeal.

This is a static source audit, not a measured completion estimate. No Discourse
server was changed or launched. Inspected local checkout:
`~/discourse/discourse`, revision `089c685aaea75328943b822f900ce374cca694b5`.
That workspace has unrelated local changes; the inspected files were unchanged.

## Observed gaps

- db/structure.sql defines public.posts, public.topics and public.users. Even
  posts/topics require timestamps, varchar, floating-point values, defaults,
  NOT NULL and schema-qualified names beyond Squeal's initial table syntax.
  The broader dump includes sequences, indexes and JSONB.
- lib/topic_query.rb uses joins (including outer joins), COALESCE, DISTINCT,
  LIMIT and OFFSET. These are actionable query-shape gaps, not a requirement
  to finish every PostgreSQL feature before displaying topics.
- The dump contains hstore, pg_trgm, unaccent and vector extensions and plugin
  tables. This is a local plugin-bearing schema; do not infer that every extension
  or plugin is mandatory for a minimal Discourse demo.
- Discourse uses the Ruby pg driver. Its existing
  config/initializers/000-trace_pg_connections.rb can trace libpq traffic with
  TRACE_PG_CONNECTIONS. Parameterized/prepared traffic and Rails catalog queries
  need to be captured in an actual boot/request trace before assigning a precise
  minimum protocol/catalog scope. The current Squeal server supports simple queries.

## Next measurable gates

1. Choose a minimal plugin set and a small, sanitized snapshot with a stated row
   count. Current Squeal execution limits will not fit arbitrary production forums.
2. Capture a local Discourse boot plus anonymous category/topic/post requests
   against reference PostgreSQL. Preserve the trace before closing connections:
   the tracing initializer deletes files on graceful connection close.
3. Inventory distinct SQL constructs, startup/catalog queries, parameter types,
   wire messages and background writes. Do not assume visitor read-only mode
   means the application issues no writes.
4. Build a reproducible import and query replay workload. Treat schema adaptations
   and disabled features explicitly; never count adapted app queries as unchanged
   upstream regression passes.
5. Prioritize missing types, protocol operations and SQL from that workload, then
   boot the actual application and verify requests against the same snapshot.
6. Add restart/recovery and representative performance checks before treating the
   instance as hosted rather than a disposable demonstration.

A small custom reader over selected Discourse tables is a separate, narrower
possible demo. Running stock Discourse against Squeal is the stronger target.
Neither requires waiting for broad PostgreSQL parity, but neither has a measured
calendar estimate yet. The earlier 'months' statement was a conservative guess.

## Source-port and security boundary

PostgreSQL's source and tests remove much design uncertainty. Porting still needs
preserved behavior across transactions, catalogs, types, client protocol and
storage. Rust's memory-safety model is not evidence that authorization, protocol,
resource-exhaustion or logic bugs are fixed. No CVE audit has been completed.
Keep the source pin explicit and review security advisories and relevant upstream
fixes deliberately as compatibility grows; do not label translation as remediation.
