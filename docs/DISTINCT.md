# Whole-row SELECT DISTINCT

SELECT DISTINCT removes duplicate projected rows for the supported scalar types.
NULLs compare equal for duplicate removal, including all-NULL rows. SELECT ALL
explicitly retains duplicates, like an unqualified SELECT.

ORDER BY must reference selected expressions, output names or output positions.
Hidden source columns and different expressions produce SQLSTATE 42P10, even
with empty input or LIMIT 0. Output alias ambiguity and ordinary binding errors
are checked first. Target expression matching happens before final unknown
literal resolution; each selected sort key resolves its unknown type as it is
processed, following PostgreSQL's transformSortClause and transformDistinctClause.

Execution materializes filtered projections within the existing row and payload
bounds, sorts projected rows in place, removes duplicates, then applies requested
ordering and pagination. Deduplication does not clone a second set of rows.
A small LIMIT or a single final distinct row cannot bypass the input work or
pre-deduplication payload limits. LIMIT 0 still binds the full query but skips
runtime source evaluation. Metadata and the SELECT command tag describe the
final output. Unordered output and ordering among tied keys are not contracts.

This is bounded sort-based execution, without spill-to-disk or planner choice.
The existing 10,000 intermediate-row and 32 MiB value-payload bounds remain;
these are not total process RSS guarantees. DISTINCT ON, aggregates, grouping,
custom collations and general PostgreSQL SQL remain unsupported. No whole-file
select_distinct.sql pass is claimed; current qualified coverage remains 2/235.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

tests/distinct_cases.py compares independent real PostgreSQL and Squeal queries,
including NULLs, multiple columns, joins, ordering membership, unknown literals,
pagination, empty schemas and transaction rollback after binding failure.
Rust checks cover SQLSTATEs, unsupported DISTINCT ON, intermediate row limits and
pre-deduplication payload limits. Storage and wire tests remain separate checks.

The command exited 0 on 2026-11-29: 17 Rust tests, six bootstrap tests,
308 differential statements and all comparison scripts, 14 wire checks, seven
transaction checks and 16 storage checks passed, along with formatting and Clippy.
The unchanged boolean test passed at
evidence/runs/1795972855352581409-965209-squeal/report.json. That report records
the pre-commit working tree. The parallel source audit found the unknown-literal
binding issue; added probes verify the corrected per-key resolution order.
