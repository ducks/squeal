# Frozen halfvec recovery fixtures

These four stores were written by the actual Squeal binary built from
`3c01f4c9c4cbc8b009fb1d34f5f8a7deca110015`, before catalog-owned vector types.
The manifest records the binary hash, SQL, COPY payload, archive hashes and
uncompressed content hashes. Every producer was killed with a transaction open.
No catalog, WAL record or checksum was synthesized or rewritten.

Coverage is append/preallocated WAL crossed with checkpoint intervals 1/1000.
The stores include legacy halfvec OIDs 8000/8001, a dimension-constrained column,
typed defaults, signed-zero default changes, finite extremes, NULL, COPY rows,
an uncommitted insert and the existing hstore/pg_trgm/unaccent registry state.

`make test-legacy-halfvec` extracts fresh copies, verifies all hashes, restores
owner-only directory permissions and starts the current server. It checks
stored rows, old type/input identities, binary parameters/results, retained
defaults, invalid dimensions and another restart after a committed insertion.
The test never modifies or regenerates these archives.

The one-time producer is `tests/capture_legacy_halfvec.py`. It requires the exact
pre-migration checkout and unchanged Rust sources; it refuses to overwrite an
existing fixture directory. Future storage formats require additional fixtures,
not replacement of these records. The parent integration plan is
`docs/VECTOR-EXTENSION-CONTRACT.md`.
