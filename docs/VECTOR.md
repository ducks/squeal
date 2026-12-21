# Native vector extension subset

`CREATE EXTENSION vector` installs native `public.vector` and `public.halfvec`
types with executable `vector_in(cstring, oid, integer)` and
`halfvec_in(cstring, oid, integer)` functions. The pinned behavioral reference
is PostgreSQL 18.7 with pgvector 0.8.7. This implements a bounded scalar subset,
not the full pgvector extension advertised by upstream's version number.

The extension, two types and two input functions receive distinct allocated
identities. Installation and comments are transactional. Rollback removes the
installation without reusing its reserved identities. Duplicate installation,
IF NOT EXISTS notices, public-schema resolution and name conflicts have real
semantics. Stored columns/defaults, typed parameters and retained input calls
require the correct catalog identity, including when the value is NULL.

Dense vectors retain 1 through 16,000 finite binary32 values; halfvec retains
binary16 values. Both support bounded dimension modifiers, string casts,
comparisons, IN, common expressions, columns, defaults, COPY, prepared
parameters and text/binary wire values. Underflow preserves signed zero.
SQL equality equates the zeros, while serialization, default identity and WAL
delta comparison preserve their distinct bits.

## Legacy stores

Fresh databases expose neither type until installation. Old catalogs with no
ownership marker recover as explicit legacy-bootstrap state, preserving halfvec
type OID 8000 and input OID 8001. They do not acquire an extension row or dense
vector type. Installing vector into a legacy store fails with a type conflict;
there is no implicit adoption or identity rewrite. Four frozen stores test
recovery and subsequent writes without regenerating the old bytes.

New catalogs persist explicit ownership metadata. Older binaries cannot read
these new catalogs; backward downgrade is not supported. Recovery validates
identity uniqueness, allocator reservations, relation/type collisions, comments,
typed values and dimensions, independently of record checksums.

## Scope and qualification

The unchanged Discourse dump passes all four extension declarations and both
enum declarations. It stops at line 118 on the first CREATE FUNCTION. Full
schema restore and actual Discourse boot/request replay remain unqualified.

Arrays, sparsevec, vector arithmetic/distance functions, dense/half conversions,
ANN indexes/access methods, extension relocation/removal and dependency catalogs
are not implemented. No rows advertise those missing objects. Existing halfvec
COALESCE/CASE modifier metadata differences and Bind-versus-Execute error-phase
differences remain documented in [halfvec scope](HALFVEC.md).

`make test-vector` checks live installation/rollback against the pinned reference
and actual WAL/checkpoint recovery. `make test-halfvec` covers existing halfvec
SQL/wire behavior with allocated identities. `make test-vector-primitives`
compares native dense text/binary values against live pgvector observations.
Broader SQL, storage, client and ActiveRecord checks remain separate evidence.
These checks do not change the last measured whole-file upstream score, 2/235.

Qualified: 311 Rust tests, 139 storage tests, 2,074 differential SQL statements,
live installation/wire comparisons and real ActiveRecord operations. The selected
Discourse import still preserves 401 tables, 6,302 rows and 367 sequences across
restart. [Milestone evidence](../evidence/milestones/011b71-vector-extension-integration.json)
records exact scope, commands and remaining gaps.
