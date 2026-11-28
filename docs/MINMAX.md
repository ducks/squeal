# GREATEST and LEAST

GREATEST and LEAST are SQL expressions over the supported boolean, int4, int8
and text types. They use the same common-type binding rules as COALESCE: mixed
integer widths widen to int8, unknown literals coerce to the selected known type,
and all-unknown arguments resolve to text. Incompatible type categories fail
during binding. Empty argument lists are syntax errors.

PostgreSQL ignores NULL arguments and returns NULL only when every argument is
NULL. Unlike COALESCE, these expressions evaluate every argument, including an
argument that cannot improve an earlier extreme value. Evaluation errors are
not suppressed. False and zero are ordinary non-NULL values.

The result uses the selected common type, including empty result sets. Default
labels are greatest and least, and explicit casts retain those labels. The bare
identifiers greatest and least can still name columns. Quoted function calls are
not aliases for these special expressions.

Text comparison uses Rust string ordering, matching UTF-8 byte ordering under
the reference database's C locale. Other PostgreSQL collations, locale providers,
domains, arrays, floats/NaN and custom comparison operators remain unsupported.
This slice does not add aggregate MIN/MAX functions or a complete type system.

## Sources and validation

The pinned PostgreSQL 18.7 source defines common-type selection in
transformMinMaxExpr (src/backend/parser/parse_expr.c). Expression initialization
in src/backend/executor/execExpr.c evaluates all arguments; ExecEvalMinMax in
execExprInterp.c skips NULL values while comparing the remaining values.

tests/minmax_cases.py supplies independent queries to the actual PostgreSQL
differential runner, including type coercion, mixed widths, NULLs, boolean values,
C-locale strings, int8 boundaries, nested expressions, filters/sorting/pagination,
eager evaluation errors, atomic inserts and transaction rollback. Its wire cases
check OIDs, NULL encoding and default labels for both empty and nonempty results.
No upstream SQL or expected-output fixture is changed by these tests, and this
feature alone does not establish another complete upstream test pass.
