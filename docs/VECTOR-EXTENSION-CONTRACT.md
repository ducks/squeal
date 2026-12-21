# Vector extension contract

This reference audit began at CREATE EXTENSION vector, line 75 of the unchanged
Discourse dump. [Native scalar installation](VECTOR.md) now passes that boundary;
the current stop is CREATE FUNCTION at line 118. The remaining text records the
reference inventory and integration requirements, including unsupported APIs.
The pinned reference is PostgreSQL 18.7 with pgvector 0.8.7, built in the isolated
prefix described by `pgvector.toml` and `scripts/build-pgvector-reference.py`.
These observations establish implementation requirements. They award no Squeal
compatibility credit by themselves.

## Observed installation and ownership

Installation creates vector, halfvec and sparsevec base types, their array
types, functions/operators and the hnsw/ivfflat access methods. The three base
types and three arrays have extension membership dependencies. Type and
function OIDs are allocated identities, not portable constants.

Installation and removal are transactional. Rolling back installation removes
its types and extension row. Reinstallation receives a different extension OID.
Duplicate installation errors; IF NOT EXISTS produces a notice. The default
extension description is `vector data type and ivfflat and hnsw access methods`.
Comment updates roll back with the transaction.

A pre-existing public.halfvec enum causes installation to fail with 42710.
The original enum and values survive. The failed installation leaves no vector,
sparsevec or extension row behind. PostgreSQL does not silently adopt an
unrelated existing type into the extension.

A table with a halfvec column prevents DROP EXTENSION without CASCADE (2BP01).
CASCADE removes the dependent column while retaining the table's independent
column. Rolling the drop back restores the original typed column and its data.
Relocation changes namespace lookup while preserving stored column values.
An empty search_path hides unqualified vector; public.vector still resolves.
vector_dims is overloaded, so a bare regproc lookup is ambiguous.

## Dense vector value contract

Dense vectors store 1 through 16,000 finite binary32 components. Binary input
uses a big-endian signed 16-bit dimension, a zero reserved word and four bytes
per component. Binary output preserves signed zero and subnormal bit patterns.
NaN/infinity and nonzero reserved fields produce 22000; incomplete protocol
data produces 08P01 and excess trailing bytes produce 22P03.

Input converts decimal text directly to float32. The probe includes adjacent
decimal values at a binary32 rounding boundary, hexadecimal input, maximum
finite magnitude, subnormals and signed underflow to zero. **Underflow to zero
is accepted by vector input**, unlike Squeal's qualified PostgreSQL float4
scalar input. The vector parser must preserve that distinction. Overflow to
infinity errors; explicitly written infinities and NaNs are also rejected.

Output always uses shortest float32 formatting, independently of
extra_float_digits. Ordinary ordering is lexicographic with dimension as the
tiebreaker for equal prefixes. Signed zeros compare equal. Dimension modifiers
require exact length; invalid modifiers and excessive input dimensions error.
vector_dims returns integer, while vector_norm and l2_distance return float8.
The probe also records original scalar statements from the pinned upstream
vector_type.sql without editing them. This is not a complete upstream test run.

## Original Squeal identity gap

The original Type::Halfvec stored only a dimension modifier. 011b70 added an
explicit OID and modifier while retaining bootstrap OIDs 8000/8001. Those
catalog rows and name resolution preprovided the type without an extension.
Existing durable data relies on those identities. The subsequent
[integration](VECTOR.md) now distinguishes legacy ownership from fresh
installation instead of merely adding a pg_extension row.

The implementation sequence is:

1. Completed in 011b68: [native dense vector values](VECTOR-PRIMITIVES.md) and their finite binary32 text/binary
   behavior. Reuse qualified formatting where semantics match; do not reuse the
   scalar float4 underflow rejection. Qualify values independently of SQL.
2. Halfvec descriptor identity preservation is complete in 011b70. Finish
   vector/halfvec registration and type resolution using actual catalog identities. Introduce an explicit catalog format distinction between
   legacy bootstrap halfvec and newly allocated extension-owned types. New empty
   databases must not expose halfvec before installation.
3. Recover legacy catalogs with their original 8000/8001 identities and explicit
   legacy ownership. Do not reinterpret stored defaults, values or columns as a
   newly installed type. A legacy type conflict must reject installation until
   a separately qualified migration resolves it. Cover actual legacy WAL and
   checkpoint fixtures, including stored rows, before changing defaults.
4. Implement real CREATE EXTENSION vector with transactional type/function
   identities, collision checks, comments, metadata budgets and process recovery.
   Expose only executable native functionality. Arrays, sparsevec, ANN indexes,
   relocation, DROP/ALTER and dependency catalogs remain explicit gaps until
   implemented; the reference inventory must not become fabricated catalog rows.
5. Qualify typed SQL, COPY and prepared wire calls, stale plans and both storage
   layouts. Replay the unchanged Discourse dump and continue at its actual next
   blocker, then qualify real Discourse boot and anonymous requests.

The captured dump contains three halfvec embedding columns and no vector ANN
index declarations. That informs the application milestone; it does not justify
accepting an empty extension installation or implementing fixture-specific SQL.

## Reproduce

```sh
nix-shell --run 'make build-pgvector-reference'
nix-shell --run 'make test-vector-extension-reference'
```

The probe verifies the pinned source archive and isolated reference manifest,
records source hashes, and retains SQL diagnostics and binary frames. Source
and raw observations stay in ignored cache/evidence directories; the committed
milestone records their hashes and qualification scope.

The frozen [legacy halfvec fixtures](../tests/fixtures/legacy-halfvec/README.md)
from 011b69 now supply actual pre-migration WAL/checkpoint bytes and stable
recovery expectations for the identity transition. Ordinary test runs must not
regenerate them with the new implementation.
