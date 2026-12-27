# Scalar-array comparisons

Squeal executes `scalar operator ANY(array)`, `SOME(array)` and `ALL(array)`
for `=`, `<>`, `!=`, `<`, `<=`, `>` and `>=`. SOME is an alias for ANY. The
right operand is an existing concrete array value, column or parameter with
a supported scalar comparison. Catalog vectors also work as right operands.
`int2vector` compares smallint elements and `oidvector` compares OID elements.
Both preserve their stored vector type and the 10,000-element input limit.
The scalar comparison evaluator decodes their canonical decimal values before
reducing comparisons. Individual vector elements cannot be NULL.

```sql
SELECT 2 = ANY('{1,2,NULL}'::int[]); -- true
SELECT 2::smallint = ANY('3 2 1'::int2vector); -- true
SELECT 0::oid <> ALL('1 2'::oidvector); -- true
SELECT 3 = ANY('{1,2,NULL}'::int[]); -- NULL
SELECT NULL::int = ANY('{}'::int[]); -- false
SELECT NULL::int = ALL('{}'::int[]); -- true
```

The ordinary scalar operator binder resolves types and casts. Both operands
are evaluated once, then comparisons reduce over the flattened array elements.
Dimensions and lower bounds do not change which elements participate. ANY
short-circuits on true; ALL short-circuits on false. Otherwise a NULL comparison
makes the result NULL. NULL arrays return NULL, and empty arrays return false
for ANY and true for ALL even when the scalar is NULL.

Parameter resolution, prepared-plan validation, variable checks and volatility
traversal include both operands. Result metadata is boolean. Non-array right
operands fail with 42809; unavailable scalar operators fail during binding.
Existing array frame, dimension, element-count and payload limits still apply.
The evaluator scans arrays linearly; there is no hashed scalar-array plan.

[ARRAY constructor syntax](ARRAY-CONSTRUCTORS.md) is available separately. Quantified subqueries and
user-defined/non-strict operators remain unsupported. Existing restricted
CHECK/default expression grammars do not gain these expressions implicitly.
Neither native views nor complete Discourse restore is qualified by this change.

## Qualification

```sh
nix-shell --run 'cargo fmt && make lint test test-scalar-array test-sql'
```

The focused test compares 893 successful conversations, two SQLSTATEs and four
prepared-protocol conversations against PostgreSQL 18.7. Cases cover NULL and
empty inputs, multidimensional arrays, nondefault lower bounds, mixed numeric
scalars, text/varchar/inet elements, filtering real table rows, parameter type
inference and binary array input. Error SQLSTATE comparisons do not claim full
diagnostic parity. Pinned parse_oper.c and execExprInterp.c guide operator
resolution and NULL/empty-array handling. No whole upstream-file pass is added.

## Catalog vector checks

Slice 011b124 adds the following checks against PostgreSQL 18.7.

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/vector_comparisons.py && python3 tests/scalar_array.py'
```

All 67 catalog vector observations matched. They include a table join with
duplicate keys, NULL and empty vectors, signed smallint and unsigned OID limits,
four prepared conversations and three error codes. The array suite also passed
893 successful comparisons, two SQLSTATE checks and four prepared conversations.
These tests use text input for vectors. Binary vector input and arbitrary
casts between vectors and arrays remain outside this slice.
