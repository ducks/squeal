# Schema lifecycle contract

This is PostgreSQL-only reference evidence, not implemented Squeal schema support.
The unchanged Discourse dump still stops at CREATE SCHEMA on line 26.
Run `nix-shell --run 'python3 tests/schema_reference.py'`.

The probe asserts actual catalog rows and SQL results for creation, duplicates,
IF NOT EXISTS notices, reserved pg_ names, dotted/quoted names, qualified tables,
missing namespaces, path precedence, creation namespace, rollback/commit, empty
and nonempty drops, CASCADE, rename and missing authorization roles. Original
protocol events are retained. Reserved-name checks precede IF NOT EXISTS for
system schemas. CREATE SCHEMA restores the session path after any temporary
creation context. Dropped path entries remain in SHOW but are skipped by lookup.

Implementation requirements:

1. Add real namespace identities and metadata to Catalog, with builtins distinct
   from user-created entries. The current catalog only has flat public relation
   maps and optional enum types. Never acknowledge creation without durable state.
2. Extend custom deserialization, validate names/identities and metadata bounds,
   preserve legacy public objects, and reject malformed stored formats. CatalogDelta
   already carries metadata; verify WAL replay, checkpoint and crash recovery with
   actual schema mutations. Charge namespace payload to the existing limits.
3. Use schema identity plus object name for relations/types. Quoted dots are part
   of an identifier, not separators. Objects with the same name in different
   schemas must remain distinct across persistence, defaults and dependencies.
4. Expand lookup/creation context beyond Public/Empty without mutable global
   state. Resolve explicit qualifications, search-path ordering and missing path
   entries. Update regclass and enum display, prepared source reanalysis, snapshots,
   INSERT/COPY targets and sequence/default/ownership boundaries together.
5. Expose actual namespace state through pg_namespace where supported. Schema
   CREATE/DROP/rename must participate in transaction ownership and failure
   atomicity. Nonempty DROP requires dependency handling; reject unsupported
   CASCADE/authorization/embedded CREATE forms explicitly until implemented.
6. Qualify engine behavior against this contract, then replay the unchanged dump.
   Schema state alone does not implement extensions or trigger functions, which
   are later objects in that dump. Full restore and Discourse boot remain gates.

The implementation can be delivered in reviewed slices, but intermediate reports
must state which lifecycle and object-lookup operations actually work. Neither
namespace metadata nor a successful CREATE tag establishes schema parity alone.
