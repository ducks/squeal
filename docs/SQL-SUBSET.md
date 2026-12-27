# Initial SQL subset

Squeal now executes the complete unchanged PostgreSQL 18.7 `boolean.sql` test.
The first pass is one test out of the 235-test pinned core schedule. It is not
full PostgreSQL compatibility. The subsequent [comments audit](COMMENTS-AUDIT.md)
brings current whole-test coverage to 2/235 without changing the engine.

## Implemented

- Bounded [finite numeric values](NUMERIC.md), decimal/exponent literals,
  exact comparisons, numeric-to-integer/float8 casts and durable defaults.
  [Numeric precision/scale modifiers](NUMERIC-TYPMODS.md) support signed scale
  and post-rounding overflow. Arithmetic and binary input remain unsupported.

- Inline [named NOT NULL constraints](NAMED-NOT-NULL.md) with stored explicit and
  generated names, and [named table CHECK constraints](CHECK-CONSTRAINTS.md).
  Other constraint kinds, ALTER CHECK and pg_constraint remain unsupported.

- [Regclass](REGCLASS.md) explicit casts, stored relation identities, text/binary
  parameters/results and literal sequence/default integration. General regclass
  defaults and automatic stale-plan replanning remain unsupported.

- Scalar [IN and NOT IN](IN-EXPRESSIONS.md) lists, with NULL semantics and
  parameter inference; subqueries and row constructors remain unsupported.

- [Searched CASE](CASE.md) selects a typed result from ordered predicates,
  with lazy runtime branches and optional ELSE.

- [SELECT DISTINCT](DISTINCT.md) removes duplicate projected rows before
  pagination; explicit SELECT ALL retains duplicates.

- In-memory tables with boolean, int2, int4, int8, oid, regproc, name, text, varchar,
  timestamp and bounded [timestamptz](TIMESTAMPTZ.md) columns, including NULL.
  The [OID type](OID.md) preserves unsigned values and its own wire metadata.
  The [name type](NAME.md) provides catalog-name metadata and bounded UTF8 strings.
  The quoted [internal "char" type](INTERNAL-CHAR.md) supports single-byte catalog
  flags; SQL CHAR(n) remains unsupported.
  [Regproc identifiers](REGPROC.md) resolve actual functions and preserve unsigned
  procedure OIDs through text/binary encodings and storage.
  [Type input functions](TYPE-INPUT.md) accept transient cstring arguments;
  cstring cannot be stored in a table or used with comparison/ordering operators.
  Immutable [pg_type and pg_range relations](TYPE-CATALOGS.md) expose only the
  supported type inventory and documented columns through ordinary queries.
- CREATE TABLE, INSERT VALUES (including multiple rows and target columns),
  DROP TABLE, SELECT, WHERE, comma cross joins and ORDER BY ASC/DESC.
- Explicit JOIN, INNER JOIN and LEFT [OUTER] JOIN ON, including chained joins and alias-aware
  predicate scope; see [join semantics and limits](JOINS.md).
- LIMIT/OFFSET with NULL/ALL and row-independent int8 count expressions;
  see [pagination semantics and limits](PAGINATION.md).
- Column and table qualification, AS aliases and implicit table aliases, quoted identifiers,
  escaped string literals, line comments and nested block comments.
- ORDER BY output aliases and one-based positions, with ambiguity checks;
  see [ordering scope](ORDERING.md).
- Boolean literals/input prefixes, casts among the initial scalar types,
  comparisons, AND/OR/NOT, IS TRUE/FALSE/UNKNOWN and IS NULL.
- Three-valued logic and runtime short-circuiting; WHERE retains only true rows.
- COALESCE with common-type binding and lazy NULL fallbacks; see
  [supported types and evaluation rules](COALESCE.md).
- [NULLIF](NULLIF.md) preserves equality operand types, while
  [GREATEST/LEAST](MINMAX.md) use common-type comparisons and ignore NULL values.
- booleq, boolne, pg_input_is_valid, and the pg_input_error_info table function.
- Typed wire schemas, SQL NULLs, command tags and boolean input-error positions.

The parser produces an AST. Binding resolves columns and scalar types into typed
expressions; the executor evaluates those expressions over table rows. No SQL is
forwarded to PostgreSQL and no results are selected by fixture text or table name.

Writes are statement-atomic: all inserted rows bind, evaluate and pass resource
checks before publication. Each database serializes statements through a mutex.
Connections to the same database see the same committed catalog. Explicit
transactions now use a private working copy under a database-wide lock, with
commit, rollback and aborted-state behavior described in TRANSACTIONS.md.
This is serialized execution, not MVCC. Multiple statements in one query message,
savepoints and isolation-level declarations remain unsupported.

## Storage modes

`--database NAME` creates an additional database when initializing a store.
`postgres` always exists. Catalogs are separate per database. Without `--data-dir`,
data is volatile. With it, versioned WAL and checkpoints preserve committed rows
and schema across process death. Restart restores the manifest's databases;
adding databases to an existing store is not implemented. Old VOLATILE directories
are rejected. See [storage contract and limits](STORAGE.md).

Initial limits: 1,024 tables/sequences per database, 128 columns per table, 10,000
rows per table or intermediate cross join, and 32 MiB budgets for stored column/
constraint metadata and value payloads, and intermediate/result rows. These are execution limits, not a total process-RSS
guarantee. Frames, connection counts and expression depth are separately bounded.

Startup accepts the timezone, datestyle and intervalstyle selections used by
pg_regress and reports them back as session parameters. Other startup options
fail explicitly. Date, timestamp and bounded timestamptz behavior are implemented
separately. CURRENT_TIMESTAMP with precision 0..6 and now() read the transaction
epoch, including stored defaults; see [clock qualification](CURRENT-TIMESTAMP.md).
Interval values and other clock expressions remain unsupported. SQL SET is
not accepted as a no-op.

## Validation and exclusions

`make test-wire` checks real TCP/psql behavior and cross-session table visibility.
`make test-sql` compares independent SQL statements with reference PostgreSQL,
including errors, NULL logic, quoted names, joins, casts and atomic failed inserts.
`make test-upstream` runs the entire unmodified boolean file through pg_regress.

The runner provisions empty postgres/regression catalogs via the server CLI and
uses pg_regress --use-existing. No fixture tables are injected. The audited boolean
file needs no test_setup or C helpers. Other schedule prerequisites still apply.

[Single-table UPDATE and DELETE](ROW-MUTATIONS.md) support WHERE and column RETURNING lists.

No claim is made for general SQL, catalogs, constraints, arbitrary functions,
subqueries, aggregates, arithmetic, UPDATE/DELETE, full cast/error parity outside
the tested subset, extensions, extended protocol or cancellation.

Typed [tsvector values](TSVECTOR.md) support normalization, comparison, text
parameters, binary results, defaults and COPY. Search query execution, dictionaries,
ranking, binary input and tsvector arrays remain unsupported.

Typed [UUID values](UUID.md) preserve 128 bits through input/output, text/binary
parameters and results, comparison, defaults and COPY. Secure version-4 generation
via gen_random_uuid()/uuidv4() and per-row defaults is described in
[RANDOM-UUID.md](RANDOM-UUID.md). Other generation versions, extraction, arrays
and typmods remain unsupported.

Typed [int4range values](INT4RANGE.md) support canonicalization, comparison,
text/binary parameters and results, input functions, defaults and COPY. Range
constructors/accessors, containment/set operations, arrays and other range types
remain unsupported.

[User-defined enums](ENUMS.md) support CREATE TYPE AS ENUM in public, typed
comparison/casts, text/binary labels, prepared statements, defaults and COPY.
ALTER/DROP TYPE, enum arrays/CHECKs, domains and composite types remain unsupported.
## Native extension-compatible values

`CREATE EXTENSION vector` installs native `public.vector` and `public.halfvec`
types with allocated input-function identities, bounded dimension modifiers,
comparisons, string casts, defaults, COPY and prepared text/binary parameters.
Legacy stores retain bootstrap halfvec identities. Vector-search operators,
ANN indexes and the rest of pgvector remain unsupported. See
[vector scope](VECTOR.md) and [halfvec scope](HALFVEC.md).
