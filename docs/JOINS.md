# Explicit joins

The supported SELECT subset includes JOIN ... ON, INNER JOIN ... ON,
LEFT JOIN ... ON and LEFT OUTER JOIN ... ON over
tables and the existing supported table function. Explicit joins form a tree and
bind more tightly than commas in FROM. ON sees the columns of its two operands,
including earlier joins within the same operand, but cannot reference an unrelated
preceding comma item. Aliases replace original table names in that namespace.
Table aliases accept both `table AS alias` and `table alias`, including quoted
identifiers and PostgreSQL ColId keywords. Clause keywords are not consumed as
implicit aliases. Function aliases and alias column lists remain unsupported.

Parentheses preserve the join tree, including a joined right operand:
`a LEFT JOIN (b JOIN c ON ...) ON ...` differs from
`(a LEFT JOIN b ON ...) JOIN c ON ...`. Redundant parentheses around a joined
table are accepted; parentheses around a lone relation are a syntax error.
Parser nesting and the complete constructed join tree each have a 64-level
limit. Combining separately bounded groups cannot bypass the tree limit.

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

Left joins additionally emit exactly one row with NULLs in the right-hand
columns when no candidate satisfies ON. An empty right input follows the same
rule. A match that is later rejected by WHERE does not produce a replacement
NULL row. Column types are bound before execution and retained for NULL results.
Left joins can be chained with inner joins; their predicates retain the same
operand-local namespace and parameter inference as inner joins.

The materializing executor uses nested loops up to 10,000 candidate pairs.
For larger products, an equality between two plain columns of the same
integer or OID type can use a lookup on the right input. Each input and
the matched output are limited to 10,000 rows. The lookup skips NULL
keys, preserves duplicate order and charges NULL-extended left rows.
All other materialized joins still reject larger Cartesian products before
evaluating ON. The 32 MiB candidate payload bound remains in effect.
A nonzero LIMIT cannot bypass either bound. Joined
source column counts are capped at 512, while SELECT output remains capped at
128; see [wide-source qualification](WIDE-JOIN-SOURCES.md). Source binding and evaluation have
a 64-level tree-depth guard. These are execution limits, not a total RSS bound.
For left joins, an empty right input counts as one candidate per left row for
the row bound. NULL-extended output also counts toward the payload budget,
including when right-side candidates were examined and rejected.

LIMIT 0 binds all names, types and ON predicates but performs no runtime source
evaluation. It therefore suppresses runtime ON errors, while an invalid column
or nonboolean ON expression still fails. This is distinct from nonzero pagination,
which operates on materialized and filtered join results.

RIGHT/FULL joins, CROSS JOIN syntax, NATURAL, USING,
LATERAL, subquery sources and join-tree aliases remain unsupported in this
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
The left-join behavior follows nodeNestloop.c: an unmatched outer tuple gets
a NULL inner tuple, and non-join filters are applied afterward.

Independent PostgreSQL differential cases exercise join rows, NULL and duplicate
keys, chained joins, comma precedence, empty inputs, name resolution and errors.
The existing transaction and storage checks remain separate obligations. See
STATUS.md for actual commands and results. Upstream join.sql includes many more
features and shared fixtures; this slice alone is not a whole-file pass.

Slice 007i2b adds `tests/left_join_cases.py`: 33 SQL comparisons, two persistent
scripts (including rollback after a runtime join error), and four raw protocol
comparisons for inferred parameters, descriptions and typed NULL rows. The named
wire suite also verifies that an already-bound left join keeps its original
snapshot after an insertion makes a previously unmatched row match.

Validation commands:

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql'
nix-shell --run 'make test-named-wire && make test-extended-wire && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

Type catalogs remain incomplete. Left joins satisfy one dependency of real
ActiveRecord discovery; this slice does not establish adapter initialization.
The unchanged boolean regression passed at
`evidence/runs/1796087770588453892-4069137-squeal/`. Whole-file credit remains
2/235; the full schedule was not rerun for this slice.

## Two-term lookups

011b121 extends the bounded integer lookup to two equality keys joined
by AND, or one equality key with another direct integer column comparison.
The executor probes a pair of keys for composite equality. It skips NULL
keys, charges every candidate before rechecking ON, and still emits one
NULL-extended row for each unmatched left row. More complex expressions
keep the original nested-loop rules. This keeps the column-to-default
join bounded as the schema grows.

Run `make lint test` in the project shell. The large join regression
covers reversed operands, duplicate keys, NULL keys, left joins,
residual filters and rejection above the 10,000 candidate limit.

## Equality with array membership

Slice 011b126 supports a two-term join between direct integer keys and
a right-hand smallint column matched with `= ANY(left_column)`. The
left column may be smallint[] or int2vector. Each distinct non-null
element probes the composite right-hand key. Sorting the matching row
positions preserves input order and duplicate rows. Repeated array
elements cannot duplicate a match. The executor rechecks the entire ON
predicate and preserves unmatched left rows.

The membership path limits the total number of elements probed to 10,000
including duplicates. Candidate and memory limits remain in force.
Other operators and computed operands retain the bounded nested loop.
`make lint test` exercises a product above 10,000, repeated elements,
NULL and empty arrays, duplicate right rows and probe exhaustion under LIMIT.

## Mixed integer widths

Slice 011b131 recognizes a direct smallint or integer column widened to a
larger signed integer type for an equality join. Signed integers already
share a representation. A second integer comparison may use a column
and an integer literal, as in `stats.topic_count > 0`. The executor still
checks the entire predicate on the matching rows. Narrowing conversions
can raise errors and keep the original bounded nested loop.

`make lint test` covers a product above 10,000, duplicates, nulls, outer
rows, both operand orders and rejection of oversized narrowing joins.
