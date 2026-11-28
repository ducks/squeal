# Explicit inner joins

The supported SELECT subset includes JOIN ... ON and INNER JOIN ... ON over
tables and the existing supported table function. Explicit joins form a tree and
bind more tightly than commas in FROM. ON sees the columns of its two operands,
including earlier joins within the same operand, but cannot reference an unrelated
preceding comma item. Aliases replace original table names in that namespace.

```sql
SELECT topics.id, users.name
FROM topics AS topics
INNER JOIN users AS users ON topics.user_id = users.id
WHERE users.active
ORDER BY topics.id LIMIT 20;
```

Source binding produces a plan with column metadata before any source rows are
evaluated. Every ON expression is bound and checked as boolean even if an input
table is empty. Duplicate FROM qualifiers and ambiguous column references fail
explicitly. Runtime joins retain a candidate only when ON evaluates to true;
false and NULL both discard it. Duplicate matching rows are preserved.

The first executor uses bounded nested loops and materializes intermediate rows.
Every join rejects a candidate Cartesian product above 10,000 pairs before ON
filtering, and checks candidate value payload against the 32 MiB budget. A
restrictive predicate or a small nonzero LIMIT cannot evade these bounds. Joined
column counts remain capped at 128, and both source binding and evaluation have
a 64-level tree-depth guard. These are execution limits, not a total RSS bound.

LIMIT 0 binds all names, types and ON predicates but performs no runtime source
evaluation. It therefore suppresses runtime ON errors, while an invalid column
or nonboolean ON expression still fails. This is distinct from nonzero pagination,
which operates on materialized and filtered join results.

LEFT/RIGHT/FULL joins, CROSS JOIN syntax, NATURAL, USING, parenthesized joined
tables, LATERAL, subquery sources and join-tree aliases remain unsupported in this
slice. There is no index/hash join, join reordering or cost-based optimizer.
Row order without ORDER BY is not a contract.
For nonzero LIMIT, source subtrees are materialized even when another comma
source is empty. A subtree can therefore raise a runtime error without producing
final rows. PostgreSQL can reorder joins; general planner-dependent expression
error ordering is not claimed by this nested-loop implementation.

## Reference and evidence

The pinned PostgreSQL 18.7 source defines ON namespace visibility in
src/backend/parser/parse_clause.c:transformJoinOnClause and left/right namespace
conflicts in transformFromClauseItem. Squeal follows that operand-local scope
without implementing outer query references or LATERAL.

Independent PostgreSQL differential cases exercise join rows, NULL and duplicate
keys, chained joins, comma precedence, empty inputs, name resolution and errors.
The existing transaction and storage checks remain separate obligations. See
STATUS.md for actual commands and results. Upstream join.sql includes many more
features and shared fixtures; this slice alone is not a whole-file pass.
