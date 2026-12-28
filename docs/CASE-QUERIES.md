# CASE query execution

Inside nix-shell, run the validation commands in spec 131. PostgreSQL 18.7
matched 32 focused observations, 32 simple CASE observations, 80 UPDATE
observations under each WAL layout, 10 comma joins and 25 series plans
and results.

Constant folding covers top-level projected CASE expressions, nested CASE
results and a subset of integer, text and Boolean operations. It skips
unreachable arms. A constant false or NULL predicate on one ungrouped
table without pagination can produce an empty Result plan. Two stored
tables in a comma join use the smaller input as the inner relation.
UPDATE FROM appends replacement rows. Unordered output remains plan dependent.

Array concatenation supports matching element types and equal ranks,
retains the left lower bound and checks the non-leading dimension bounds.
Different nonempty ranks are unsupported. A constant invalid concatenation
reports the error during execution, so a client can receive RowDescription
before SQLSTATE 2202E. The differential test uses a stored array.

Repeat the standalone pg_regress command in PSQL-CROSSTAB.md with case
as the test name. The unchanged case output matches through expected
line 345 and the final enum array example. The PL/pgSQL, user domain
and equality operator blocks still differ. This is a partial result.
