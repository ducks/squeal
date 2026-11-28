# SELECT pagination

Slice 005a adds LIMIT and OFFSET to the supported SELECT subset. It is one
bounded part of the SQL/catalog epic, not completion of that epic.

```sql
SELECT name, seq FROM sensors
WHERE enabled ORDER BY seq DESC LIMIT 20 OFFSET 40;
```

Both clause orders work. LIMIT ALL and LIMIT NULL mean no count bound;
OFFSET NULL means zero. Counts use int8 coercion for the supported row-independent
expressions. Negative LIMIT and OFFSET report SQLSTATE 2201W and 2201X.
Boolean/text typed counts fail with 42804; unknown string literals can coerce to
int8. References to query columns fail with 42P10. Unresolved columns still fail
name binding. Invalid and overflowing integer inputs retain distinct SQLSTATEs.

Binding still happens for LIMIT 0, preserving result schema and name/type errors.
Runtime row filters, projections and sort keys are not evaluated for LIMIT 0.
Sorting precedes page selection. In our tested simple ordered plans, PostgreSQL
evaluates projection casts before limiting; Squeal does the same, including errors
from rows outside the returned page. Without ordering, evaluation stops after
enough qualifying rows for OFFSET plus LIMIT. OFFSET rows still evaluate output
expressions. Counts are clamped before usize conversion and slicing, avoiding
overflow for int8-sized offsets/counts.

For nonzero LIMIT, source rows and joins are materialized under existing limits
before pagination. A small page cannot bypass the 10,000 candidate-row or 32 MiB
memory budgets. LIMIT 0 binds source metadata but skips runtime source execution.
This does not yet provide an index scan, streaming executor, bounded
sort, or a large-table performance claim. Ties require an explicit secondary
sort key for deterministic paging; no order is promised without ORDER BY.

FETCH FIRST/NEXT, WITH TIES, subquery counts, parameters and unsupported scalar
expressions remain unsupported. LIMIT/OFFSET does not add them implicitly.

## Evidence and upstream scope

Primary references are pinned PostgreSQL 18.7's
src/backend/parser/parse_clause.c (transformLimitClause and variable checks),
src/backend/executor/nodeLimit.c (NULL, negative counts and execution ordering),
and src/test/regress/sql/limit.sql.

The independent real-server differential tests in tests/sql_differential.py cover
sorted/filtered pages, duplicate and NULL values, both clause orders, NULL/ALL,
zero and negative counts, bigint extremes, overflow, type/variable errors,
cross joins, evaluation errors and transaction rollback after a count error.
Unit tests additionally assert SQLSTATEs, empty-result schema, command tags,
unsupported syntax and the unchanged cross-join resource limit.

The whole upstream limit.sql is not claimed as supported or passed. It relies on
onek, tenk1 and int8_tbl fixtures from earlier schedule stages; later sections
also need cursors, FETCH, sequences, subqueries, generate_series, volatile and
set-returning functions, aggregates and EXPLAIN. Its conservative dependency
closure remains every preceding stage in parallel_schedule, as described in
DEPENDENCIES.md. No fixtures or expected outputs were changed, and no reduced
copy of that file is scored. The exact whole-test score remains 1/235.
