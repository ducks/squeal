# COALESCE semantics

Slice 005b implements the SQL expression COALESCE for boolean, int4, int8, text
and unknown literals. It is syntax, not a generic function or a user-defined
function named "coalesce".
The bare identifier coalesce can still name a column; parentheses select the
special expression syntax.

All arguments bind before execution, even when an earlier argument is non-NULL.
The binder chooses a common type: equal known types stay unchanged, mixed int4
and int8 widen to int8, and unknown literals coerce to the selected known type.
An all-unknown list resolves to text. Incompatible known type categories fail
with SQLSTATE 42804. Invalid unknown literals can fail coercion during binding.

At runtime, arguments evaluate left to right until the first non-NULL value.
False and zero are values, not missing values. Unused runtime expressions are
not evaluated. This distinction is tested with a column cast that would fail if
executed; it does not promise to suppress parse, binding or type errors.
PostgreSQL planner constant folding is not generally implemented by Squeal.

Result labels default to coalesce, and wire type OIDs reflect the common type,
including empty results and all-NULL rows. COALESCE works in projections, filters,
sort keys, INSERT VALUES and row-independent LIMIT/OFFSET expressions. Column
references inside a count still fail pagination's variable check.

The expression retains parser/binder depth and token limits. It does not change
the storage format, supported scalar types, transaction model or row budgets.
Domains, collations, arrays, variadic expansion, set-returning functions and
user-defined functions are not added by this slice.

## Reference and validation

Reviewed pinned PostgreSQL 18.7 sources: transformCoalesceExpr in parse_expr.c,
select_common_type in parse_coerce.c, FigureColnameInternal in parse_target.c,
and the COALESCE executor logic in execExpr.c.
The common-type algorithm here covers only Squeal's supported scalar subset;
it does not claim PostgreSQL's complete type/coercion system.

The real-server differential suite covers unknown and NULL inputs, mixed integer
widths, incompatible types, nested expressions, binding errors in unused branches,
runtime short circuit, ordering, pagination and statement/transaction atomicity.
Raw TCP tests check type OIDs and NULL encoding for both populated and empty
results. A storage test inserts computed values, kills the server and checks them
after reopening the same directory. Unit checks cover SQLSTATEs, quoted function
names and the nesting bound.

Upstream case.sql includes COALESCE but also CASE, NULLIF, floating-point values,
arithmetic, UPDATE, subqueries, functions, domains, arrays and custom operators.
It has not been run or claimed as a new complete upstream pass. Its conservative
schedule prerequisite closure remains all preceding stages, per DEPENDENCIES.md;
no minimal standalone closure is claimed. The unchanged boolean test remains
the sole whole-test pass. Differential statements are independent tests, not
modified upstream fixtures.
