# Native pg_trgm scalar integration

CREATE EXTENSION pg_trgm installs real native scalar functions in public. It
allocates durable extension/function identities and records a pg_extension row
targeting pg_trgm 1.6, the version supplied by the PostgreSQL 18.7 reference.
This is an explicit compatibility subset, not the complete extension.

Implemented calls are show_trgm(text), similarity(text,text) and
similarity_dist(text,text). Extraction returns text[]; similarity and distance
return real/float4 with OID 700 and four-byte binary output. SQL NULL propagates.
Calls run the independently qualified Rust algorithms, without loading a
PostgreSQL C module or forwarding execution to PostgreSQL.

## Catalog and transaction behavior

Installation supports optional IF NOT EXISTS and SCHEMA public. Duplicate
installation fails; IF NOT EXISTS emits a notice and preserves existing state.
Other schemas and unsupported extension options fail explicitly.

Identifiers come from the shared durable relation/type allocator. A rolled-back
installation disappears, but consumed identities remain reserved. Registry
validation rejects duplicate or colliding identities, unknown formats, missing
functions, invalid comments and identities beyond the allocator high-water mark.
Both the extension and its functions survive WAL/checkpoint recovery.

COMMENT ON EXTENSION replaces/removes the actual description exposed through
pg_description. NULL and an empty string remove it. Comments share the existing
64 KiB bound. Catalog accounting covers retained metadata and generated caches.
The scalar trigram installation adds no type, so it uses the shared pg_type
catalog unless another installed feature requires dynamic type rows.

Unqualified function lookup follows search_path; public-qualified calls work
with an empty path. regproc resolves actual installed function identities.
Retained bound calls validate their function/extension identities before
execution. Prepared INSERTs from a rolled-back installation fail explicitly
rather than calling a replacement installation. Prepared SELECTs retain SQL
syntax and resolve against current state: missing functions fail, including
under a short-circuit expression, and reinstalling permits fresh resolution.
This does not claim PostgreSQL's full dependency invalidation/replanning behavior.

## Bounds and gaps

The native algorithm follows the pinned libc C locale, where non-ASCII bytes
separate words. Other collations are not implemented. Inputs are bounded to
1 MiB each. show_trgm also respects the existing 10,000-element array limit;
exceeding it fails with 54000. Similarity does not need to materialize a SQL
array, so it is not constrained by that output-array limit.

Threshold settings, similarity/distance operators, word similarity, strict word
similarity, GIN/GiST access methods, gtrgm index keys, extension relocation,
upgrades and DROP/ALTER lifecycle remain unsupported. General role/privilege
enforcement and full pg_proc/dependency catalogs also remain gaps. The 1.6
version row identifies the behavioral target, not full extension completeness.

```sh
nix-shell --run 'make test-pg-trgm'
nix-shell --run 'make lint test test-storage'
```

Focused probes compare real PostgreSQL/Squeal SQL and wire behavior, supported
extension catalog rows, lookup and NULL handling. Successful frames and notices
compare normalized wire output; error cases compare SQLSTATE. Recovery tests
kill real server processes, validate durable identities and committed scores,
and verify rollback and comment deletion. Valid-checksum mutations separately
exercise metadata validation. These probes award no complete upstream test-file
passes; full unchanged restore and actual Discourse boot remain separate gates.

The 011b64 replay passed the pg_trgm installation and comment, reaching
unaccent at line 61. With 011b66 unaccent integration, the unchanged dump now
reaches CREATE EXTENSION vector at line 75.
