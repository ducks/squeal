# Anonymous exception blocks

A DO block can run one inclusive integer FOR loop. The body accepts
permanent-table INSERT VALUES and INSERT SELECT statements, IF EXISTS
and IF NOT EXISTS with simple projections, literal raises and a protected
BEGIN block with a named exception handler. Loop variables bind to plain
VALUES expressions including arithmetic. SELECT expressions retain their
SQL column scope. Scalar PL/pgSQL functions use their existing interpreter.

Each protected block operates on a clone of its parent catalog. Rows share
immutable storage until a write. A successful block replaces its parent.
An error discards the clone before the matching handler executes. Errors
without a matching handler abort the outer statement. The enclosing
session transaction controls final publication and durability.

This approach discards aborted index entries along with the child snapshot.
Squeal has no PostgreSQL heap dead tuples or kill_prior_tuple hint bits.
The same indexed scan and insert implementations run inside the block
as outside it.

Slice 732 raises the integer loop limit to 2,048 iterations. The maximum remains 4,096 executed actions.
The parser enforces the existing body and statement limits, eight levels
of control flow and one active exception scope. Handler matching supports
a bounded set of named SQLSTATE conditions. Temporary relations, sequence
defaults, RETURNING and ON CONFLICT are unsupported here.

The isolated PostgreSQL 18.7 pg_regress run passes unchanged mvcc.sql.
`python3 tests/aborted_subtransactions.py` compares rollback, successful
blocks, retained handler writes, uncaught errors and restart in both WAL
layouts. It also checks that execution limit failures leave no rows.
