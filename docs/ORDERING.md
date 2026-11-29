# Ordering by output names and positions

ORDER BY resolves a bare name against the SELECT output first. If no output
matches, it resolves against the source columns as before. Qualified references
and names inside expressions resolve against source columns, not output aliases.

```sql
SELECT name AS display_name, id FROM users ORDER BY display_name, 2 DESC;
```

Repeated output names are valid only when all matching projections have the
same bound expression and type. Different expressions sharing a name produce
SQLSTATE 42702. Output labels themselves are excluded from expression identity.
Integer positions are one-based and count expanded wildcard columns. Positions
outside the output list produce 42P10; bare non-integer constants produce 42601.
Binding checks run even with empty inputs or LIMIT 0.

PostgreSQL distinguishes a numeric unary-plus expression from an ordinal:
ORDER BY +0 is a constant expression, while ORDER BY 0 is invalid. The parser
preserves that distinction for its supported signed integer literals. General
arithmetic and unary operators over arbitrary expressions remain unsupported.

Resolved output keys reuse already evaluated projection values. Existing sorting
keeps NULLs last for ASC and first for DESC; pagination follows sorting. Existing
column, row and payload limits still apply, including the sort-key payload.
No ordering is promised without ORDER BY, or among equal sort keys.

This implements the supported subset of PostgreSQL 18.7
src/backend/parser/parse_clause.c:findTargetlistEntrySQL92. DISTINCT, DISTINCT ON,
GROUP BY, explicit NULLS FIRST/LAST and collation selection remain unsupported.
Whole-row DISTINCT was added in [slice 005f](DISTINCT.md); the exclusions above
describe the original ordering slice. The whole upstream score remains 2/235.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-upstream'
```

Independent cases in tests/order_cases.py compare results and diagnostics against
real PostgreSQL, including ambiguity, quoted aliases, qualification, wildcard
ordinals, invalid constants, NULLs, pagination, empty-result headers and failed
transaction rollback. Rust checks cover error SQLSTATEs and projection limits.

The command exited 0 on 2026-11-29: 16 Rust tests, six bootstrap tests,
251 differential statements and all comparison scripts, 14 wire tests, seven
transaction tests, formatting and Clippy passed. The unchanged boolean run is
retained at evidence/runs/1795963953330116868-608923-squeal/report.json. This run
records the implementation working tree before commit, not a clean revision.
