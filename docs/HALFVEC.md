# Native half-precision vectors

Slice 011b38 implements `public.halfvec`, using pgvector 0.8.7 on PostgreSQL
18.7 as the executable reference. `pgvector.toml` records the source archive and
checksum. `make build-pgvector-reference` creates an isolated reference install
and verifies that the baseline PostgreSQL artifacts remain unchanged.

## Supported values

Vectors contain 1 through 16,000 finite IEEE binary16 values. Input parses each
component as a C-locale float32, rounds to binary16 and rejects overflow, NaNs
and infinities. Underflow and signed zero follow the reference. Text output uses
PostgreSQL's shortest float32 representation of the stored half values.

Binary input/output contains a signed 16-bit dimension, a zero reserved word,
then big-endian binary16 components. Bounds, reserved fields, component validity
and trailing bytes are checked. Dimension modifiers enforce exact length.
Comparisons are lexicographic; equal prefixes sort by dimension. Positive and
negative zero compare equal while retaining distinct text/binary representations.

Casts from strings, casts to strings, ordinary comparisons, IN, defaults, COPY,
prepared parameters and durable storage use the same typed values. Arrays,
distance functions, vector arithmetic and vector indexes are unsupported.
The input-validation functions preserve pgvector's hard errors for invalid
halfvec input, including dimension mismatches.

## Names and identities

Squeal provides this type natively in `public`. It resolves as `halfvec` or
`public.halfvec`, never `pg_catalog.halfvec`. Its bootstrap type OID is 8000 and
its executable input function `public.halfvec_in` has OID 8001. These are
Squeal-local identities, deliberately outside the user allocator range and not
claims about PostgreSQL extension OIDs. Tests look up each server's actual OIDs
before checking wire metadata. The native catalog row is counted separately
from the shared PostgreSQL built-in inventory.

The public type name is reserved against tables, sequences and enum definitions.
Recovery rejects older catalogs with conflicting names rather than changing the
meaning of stored references. CREATE EXTENSION vector remains unsupported:
native halfvec support is not a full pgvector installation.

## Storage and bounds

Storage retains the exact finite half words. Deserialization rejects malformed
words, dimensions and shapes; catalog validation enforces column modifiers.
Default identity and WAL change detection compare representations, preserving
signed-zero changes even though SQL equality treats the zeros as equal.

Input text is bounded to 1 MiB, in addition to existing SQL/frame limits. Value
and snapshot budgets charge stored words and worst-case decimal rendering.
The implementation uses the existing libc dependency for locale-isolated input;
it does not change the process locale.

## Qualification scope

The original three embedding tables contain no retained rows. Their declaration
and empty COPY checks are separate from generic populated-value and recovery
tests. The table audit preprovides native halfvec and loads the original enum
prerequisites, then creates/drops each table independently. It does not qualify
extension installation, catalog capacity, separate DDL/data or Discourse startup.

`make test-halfvec` runs the extension reference comparisons; `make test-storage`
includes halfvec recovery and corruption checks. The upstream whole-file score
remains 2/235 and is not rerun by these tests.

Expression simplification metadata is a remaining planner gap: PostgreSQL can
report a known result dimension for COALESCE or CASE, including a column with a
NULL fallback, while Squeal reports an unspecified modifier when input modifiers
differ. Named checks assert each
server's actual metadata and equal values separately, with no exact metadata
parity credit. Prepared typmod errors can occur at PostgreSQL Bind and Squeal
Execute; phase differences are likewise recorded separately.

See [milestone evidence](../evidence/milestones/011b38-halfvec-values.json) for
counts, commands, exact scope and artifact hashes. Raw local evidence is in
`evidence/runs/20261215-halfvec`.

The [vector extension contract](VECTOR-EXTENSION-CONTRACT.md) records the next
identity migration requirements. Legacy bootstrap identities must remain valid
through recovery; newly installed extension types need actual catalog ownership.

011b70 [makes type descriptors identity-bearing](HALFVEC-IDENTITIES.md). Legacy
OID 8000 remains the only registered halfvec identity. New metadata writes the
OID explicitly; legacy null/integer descriptor encodings remain readable.
