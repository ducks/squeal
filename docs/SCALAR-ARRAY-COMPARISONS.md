# Scalar-array comparisons

Squeal executes `scalar operator ANY(array)`, `SOME(array)` and `ALL(array)`
for `=`, `<>`, `!=`, `<`, `<=`, `>` and `>=`. SOME is an alias for ANY. The
right operand is an existing concrete array value, column or parameter with
one of the supported element types: int4, int8, text, varchar or inet.

```sql
SELECT 2 = ANY('{1,2,NULL}'::int[]); -- true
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
