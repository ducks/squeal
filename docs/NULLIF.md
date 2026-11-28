# NULLIF semantics

NULLIF compares two scalar expressions and returns SQL NULL only when their
equality comparison is true. Otherwise it returns the first argument. Both
arguments are evaluated before the NULL checks, so an invalid second-argument
runtime cast still fails when the first argument is NULL. This differs from
COALESCE's short circuit.

Supported equality operands are boolean, text, int4 and int8. Unknown literals
are resolved by the equality operand types: two unknowns become text; one
unknown is coerced to the known operand's type. Incompatible known categories
are rejected. PostgreSQL has cross-width integer equality operators, so
NULLIF(int4, int8) returns int4 while NULLIF(int8, int4) returns int8. Widening
both arguments as for COALESCE would be incorrect. Unknown arguments can change
the first argument's type when resolving the equality operator.

The default output label is nullif, including casts of the expression. Empty
results retain the resolved first-argument type. Bare nullif can still name a
column; a quoted function named "nullif" is not this special SQL expression.
The parser requires exactly two arguments. Existing token/nesting, result and
storage limits remain unchanged.

Primary references in pinned PostgreSQL 18.7 are transformAExprNullIf in
src/backend/parser/parse_expr.c and EEOP_NULLIF in
src/backend/executor/execExprInterp.c. Real-reference probes confirmed integer
return types and eager argument evaluation. Independent differential cases live
in tests/nullif_cases.py and run against both engines through the shared runner.

This is a scalar subset, not support for operator overloading, domains, arrays,
numeric/float types, collations or PostgreSQL's full operator resolution rules.
Upstream case.sql exercises NULLIF alongside CASE, floating-point arithmetic,
UPDATE, subqueries, functions, domains and custom operators. This work alone
does not constitute a whole-test pass and does not change upstream fixtures.
