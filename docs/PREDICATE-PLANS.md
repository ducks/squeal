# Null tests in scan and join plans

The planner checks simple column null tests against base table constraints.
A provably true OR branch removes the clause. All branches must be provably
false to suppress a scan. A left join loses right-side proofs after its ON
condition, and a full join loses both sides. Inherited scans evaluate each
child using its physical column mapping.

FULL JOIN supports direct integer equality between two tables. The merge
executor sorts both inputs, expands duplicate matches, keeps unmatched rows
and never matches two NULL keys. Input and output row counts are bounded
at 10,000 and output values at 32 MiB. FULL JOIN USING and non-equality
conditions remain unsupported. Independent simple left joins may be moved
inside a materialized input when its first relation is known nonempty.

Inside nix-shell, run the validation commands in spec 145. The focused
comparison matched 73 observations per WAL layout against PostgreSQL 18.7,
including restart and unmatched rows on each side. Related comparisons
covered 46 inheritance observations plus 20 after restart, 62 table plan
observations per layout, 52 derived table observations, 15 JOIN USING cases,
20 grouped join checks and seven SQLSTATE comparisons. The grouped join
test now checks column aliases on derived tables against PostgreSQL. Splitting
named and derived source parsing keeps the 64-level nesting limit usable.

Run the standalone pg_regress command in PSQL-CROSSTAB.md with predicate
as the test name. The isolated probe from e8243db matched all sections
except the ALTER TABLE SET/DROP NOT NULL commands and their dependent
inheritance plans. Full qualification requires the separate ALTER TABLE
implementation in spec 147.

After merging ALTER COLUMN SET and DROP NOT NULL, the complete unchanged
`pg_regress --use-existing predicate` passed in a fresh database.
