# CASE expressions

Squeal supports `CASE WHEN condition THEN result ... ELSE fallback END`.
ELSE is optional and defaults to NULL. Conditions are tested in order; only the
first true condition's result is evaluated. False and NULL conditions advance to
the next branch. Later predicates and unselected results are skipped at runtime.

Every branch is bound before execution. Invalid names or incompatible types in
unreachable branches still fail, including on empty inputs and with LIMIT 0.
Predicates must coerce to boolean. Result types use the supported common-type
rules, considering ELSE first as PostgreSQL does; all-unknown results become text.
Typed NULLs preserve the selected result type and empty results retain metadata.
The default output label is case, except where PostgreSQL derives a stronger
label from the ELSE expression, such as a column or function name.

CASE works within projections, filters, joins, inserts, DISTINCT, ordering and
row-independent pagination expressions. Existing expression-depth, row and payload
limits apply. Arbitrary subqueries and functions remain outside this slice. PostgreSQL planner-time
constant folding and its error timing are not generally implemented; runtime
laziness is tested using row-dependent expressions rather than claiming planner
equivalence. No complete upstream case.sql pass is claimed. Coverage remains 2/235.

## Simple CASE

The simple form evaluates one operand per row and compares it to each
WHEN value in order. A NULL comparison never matches, even when both
inputs are NULL. Each comparison resolves equality separately. An untyped
operand starts as text, while a typed operand guides the coercion of
untyped WHEN values. The chosen result follows the same rules as searched
CASE. Discourse uses this form to order results by category priority.

```sql
SELECT id FROM categories
ORDER BY CASE search_priority WHEN 5 THEN 3 WHEN 2 THEN 1 ELSE 2 END DESC, id;
```

The parser retains the operand in stored views. Existing searched CASE
expressions decode with no operand. The supported comparisons follow the
same type limits as scalar IN comparisons.

```sh
make lint test
cargo build --bin squeal
python3 tests/simple_case.py
```

The focused suite matched 32 PostgreSQL 18.7 observations, including
category ordering, mixed numeric widths, NULLs, lazy WHEN and THEN
expressions, errors, prepared parameters and a stored view after restart.
A volatile boolean operand always selected one of the two matching arms
across 125 rows. A unit test decodes the older stored expression shape.

## Searched CASE source and evidence

The pinned PostgreSQL 18.7 parser's transformCaseExpr in parse_expr.c transforms
WHEN branches before ELSE, then places ELSE first for common-type selection.
parse_coerce.c defines that selection; upstream case.sql documents broader cases.
The .arf slice records these source paths explicitly.

Validation commands:

```sh
nix-shell --run 'make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run 'cargo fmt && make test && make lint'
```

The first command passed 363 differential statements and all comparison scripts,
14 wire checks, seven transaction checks, 16 storage checks, and the unchanged
boolean test. Its pre-commit report is
evidence/runs/1795982680188071041-1501501-squeal/report.json.
After adding the explicit nesting/SQLSTATE regression, the second command passed
18 Rust tests, six bootstrap tests, formatting and Clippy. Independent tests live
in tests/case_cases.py; resource checks are in src/server/sql/tests.rs.
