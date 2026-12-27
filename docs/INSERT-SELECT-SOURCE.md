# Inserting rows from a query

Discourse inserts group read positions from a join of topic permissions
and group memberships. Simple queries can now use a SELECT source, including
joins, filters and ordering, with INSERT and column RETURNING lists.

The engine validates assignment types even for an empty selection. It
materializes the source under row and byte limits before changing the
target. Self reads see the original rows. The normal INSERT path applies
defaults, constraints, triggers and indexes. ON CONFLICT accepts at most
one source row. Larger conflict batches and extended protocol source
queries fail explicitly. Unknown string literals in a direct projection
without stars or unions can take the destination type.

Run `make test-login-queries lint test`. The 80 PostgreSQL comparisons
include 16 new checks for joined input, empty selections, mismatched
columns, conflicts, atomic duplicate rejection and self reads.
