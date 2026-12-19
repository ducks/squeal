# Native hstore integration

Hstore is implemented independently in Rust. CREATE EXTENSION hstore installs a
bounded public-schema type and native function identities in the real catalog.
It does not load PostgreSQL C modules or forward queries to PostgreSQL.

This is a compatibility subset of hstore 1.8, the version installed by the pinned
PostgreSQL 18.7 reference. The extension version row identifies that target; it
is not a claim that every extension function, operator or index class works.

## Implemented behavior

- CREATE EXTENSION hstore, with optional IF NOT EXISTS and SCHEMA public.
  Repeated IF NOT EXISTS emits the duplicate-extension notice. Unsupported
  extensions/options and non-public installation fail explicitly.
- Dynamic type, extension and function OIDs, reserved through the durable catalog
  allocator. Rollback removes the installation while keeping consumed identities
  reserved. Installation and dependent values survive WAL/checkpoint recovery.
- pg_extension exposes oid, extname, extnamespace and extversion for this actual
  installation. pg_type exposes the installed type and its executable input
  function. Function names resolve through regproc with search-path visibility.
- Typed columns, casts to/from text, literal defaults, INSERT and text COPY.
  Prepared text/binary parameters and result encoding use the installed type ID.
  Stored/default/parameter identities must match their declared types.
- hstore_in, hstore_out, hstore_send, fetchval, exist, defined, hs_contains,
  hs_concat, delete(hstore,text), hstore(text,text), and hstore_cmp.
- Lookup (->), existence (?), containment (@> and <@), concatenation (||),
  equality and inequality. Ordering uses PostgreSQL's payload/entry comparison,
  including null markers. Ordinary <, <=, > and >= are rejected: PostgreSQL's
  hstore extension uses separate internal comparison operators, not those names.
- Public qualification and empty search_path behavior. Bound functions retain
  their installed identities and validate those identities before evaluation.

## Bounds and remaining gaps

The [codec bounds](HSTORE-CODECS.md) remain: 1 MiB input/canonical binary payload
and 16,384 input pairs. Catalog and snapshot accounting additionally charges
values, function metadata and generated catalog caches. Recovered metadata must
have the supported format, the expected function set, unique in-range identities,
no relation/type collisions and a valid allocator high-water mark. Recovered
values must be canonical and match their column identities.

[Extension comments](EXTENSION-COMMENTS.md) support transactional replacement,
removal and real pg_description rows.

DROP/ALTER EXTENSION, relocation, version upgrades,
hstore arrays, array/record constructors, remaining conversion functions,
subscripts, index operator classes, pg_proc/pg_operator/dependency catalog
coverage and general role/privilege semantics remain unsupported. The hstore
subtraction operator is not yet implemented. Unsupported overloads must not be
silently coerced to the supported overload: delete with an unknown second
argument is explicitly rejected pending its hstore/array overloads. regproc
lookup of overloaded names hstore and delete reports ambiguity.

Direct-column RowDescription origin metadata remains a separate protocol gap.
Focused SQL comparisons use expression projections to isolate value behavior;
they do not claim to resolve that gap. Focused errors compare SQLSTATE, while
successful events and notices compare normalized wire output. No exact full
upstream-file pass is awarded by these probes.

## Qualification

With the pinned reference and its hstore contrib module installed:

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/hstore_integration.py'
nix-shell --run 'make test-hstore-codecs'
nix-shell --run 'make lint test'
nix-shell --run 'make test-storage test-sql test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
```

The focused probe uses real TCP clients against both engines, tests transaction
rollback, notices, functions, casts, operators, COPY, explicit dynamic parameter
OIDs, ordering, and process-kill recovery in WAL-only/checkpoint modes. Storage
corruption tests recompute valid record checksums before checking rejection, so
checksum failure cannot substitute for metadata/value validation. The shared DDL
path also now marks enum-only transactions dirty; the recovery probe qualifies a
standalone enum creation without relying on a later table write to publish it.

Full unchanged Discourse dump import and actual Discourse boot remain separate
requirements. Successful extension installation alone does not satisfy either.
