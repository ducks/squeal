# Native unaccent transformation

CREATE EXTENSION unaccent installs the default PostgreSQL 18.7 transformation
as an executable native unaccent(text) function in public. The installation
has durable extension/function identities and a pg_extension row targeting
unaccent 1.1. This is a scalar compatibility subset, not the full text-search
extension. No PostgreSQL code or C module runs inside Squeal.

The unmodified rules and their PostgreSQL copyright notice live in
`src/server/sql/unaccent_data`. All 2,661 source strings in this pinned file
are single Unicode scalars, verified by a test. The lookup preserves replacement
spaces, decodes doubled quotes, removes rules with no replacement, and copies
unmatched characters unchanged. It does not recursively transform replacements
or apply Unicode normalization. This is deliberately not a general parser for
user-provided dictionary files: custom multi-character rules would require
PostgreSQL's longest-match semantics.

Input and output each have a 1 MiB limit (`54000`). Output expansion is checked
before appending each replacement. NUL is rejected (`22021`). The immutable
rule lookup initializes once; it has no per-database mutable state.

`make test-unaccent-primitives` starts a separate pinned PostgreSQL reference,
collects results for every rule, upstream examples, all rules concatenated and
400 seeded mixed-Unicode strings, then compares the Rust output exactly. The
probe checks that the vendored rules equal the pinned source file. PostgreSQL's
`contrib/unaccent` must first be built and installed in the reference prefix.

## SQL and durable state

Calls accept text, varchar, name and unknown literals/parameters through text
coercion, return text (OID 25) and propagate SQL NULL. Public-qualified calls
work with an empty search_path; unqualified calls require public visibility.
The two-argument regdictionary/text overload fails explicitly with 0A000.
regproc input rejects the overloaded unaccent name as ambiguous, matching
PostgreSQL; there is no claim of complete pg_proc or regprocedure support.

Installation supports IF NOT EXISTS and SCHEMA public. Existing installations
produce the duplicate error or notice as appropriate. COMMENT ON EXTENSION
updates real pg_description state; NULL or empty strings delete the comment.
Comments retain the shared 64 KiB bound and metadata/cache accounting.

The shared durable allocator reserves extension/function identities even when
installation rolls back. Persisted metadata validates format, function set,
comment bounds, allocator bounds and collisions with relations, enums and
other extensions. Catalog serialization preserves both identities.

Prepared SELECTs retain syntax and resolve functions against current state.
Prepared INSERTs retain bound identities and reject calls from a rolled-back
installation even after reinstall. These are Squeal's existing prepared-plan
semantics, not full PostgreSQL dependency invalidation/replanning.

The default rule set is immutable embedded data. Custom dictionaries/rules,
regdictionary, ts_lexize, text-search dictionary/template catalogs, ALTER/DROP,
relocation, upgrades and general privilege enforcement remain unsupported.
Version 1.1 identifies the reference target, not extension completeness.

`make test-unaccent` compares successful SQL/wire output against PostgreSQL,
error SQLSTATEs, comments, lookup, NULLs, every default rule and mixed strings.
It also kills real processes to check rollback, committed values and extension
identities through WAL/checkpoint recovery. Storage tests mutate metadata with
valid checksums and require startup rejection, then check both storage layouts.
Full unchanged dump restore and actual Discourse boot remain separate gates.

The unchanged strict Discourse dump now passes unaccent installation and its
comment, stopping at CREATE EXTENSION vector, line 75. The full dump is not yet
restored.
