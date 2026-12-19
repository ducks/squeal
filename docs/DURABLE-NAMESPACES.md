# Durable namespace catalog

Slice 011b56 is qualified. Basic CREATE SCHEMA now creates versioned,
transactional catalog metadata with a stable namespace identity. pg_namespace
exposes oid and nspname for public, pg_catalog and created schemas. Reads follow
the implicit catalog lookup rule; pg_namespace also has builtin regclass identity.
Namespace data is copied into portal snapshots, and cached catalog rows are
invalidated when a namespace is created.

The registry permits at most 128 user schemas. Names are bounded to 63 bytes without PostgreSQL truncation parity. Identity high-water marks
are validated, malformed stored state is rejected, and metadata plus cached rows
are charged conservatively to catalog/snapshot budgets. Namespace creation validates
a candidate catalog before publishing it. Legacy catalogs without the metadata
field load with their existing public objects intact. WAL metadata deltas and
checkpoints carry the new state.

Tests cover serialized migration, duplicate/reserved names, malformed metadata,
capacity and OID exhaustion, transactional visibility and rollback. Real process
kills exercise WAL and checkpoint recovery with an uncommitted schema creation.
Committed names/identities survive, rolled-back or abandoned creations do not.
Additional on-disk tests recompute checksums after corrupting namespace metadata
and verify startup rejection; legacy on-disk catalogs retain their rows across
migration and subsequent restart.

Current scope is deliberately explicit: IF NOT EXISTS, AUTHORIZATION, embedded
DDL, DROP/rename and objects in non-public schemas remain unsupported. The
namespace catalog exposes only oid/nspname, not owner/ACL columns. This is not
full namespace or privilege parity. Schema-aware object keys and lookup are still
required for subsequent non-public objects, including the dump's routines.

The unchanged dump now passes CREATE SCHEMA and stops at line 33 on the hstore
extension. Full import and actual Discourse boot remain unqualified. Focused
qualification passes 19 PostgreSQL comparisons, two recovery scenarios and four
explicit unsupported-form checks. All 276 Rust/22 Python tests, 126 storage tests, 2,074 SQL comparisons and
wire/transaction/ActiveRecord checks pass.
