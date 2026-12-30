# Scalar PL/pgSQL blocks

Run `cargo build --bin squeal && python3 tests/scalar_blocks.py && make lint`.

All 24 statements matched PostgreSQL 18.7, including formatted notices for
56 conversion rows before and after restart, a client-only encoding, nested
conditionals, NULLs, and repeated calls. In an isolated pg_regress run the
remaining encoding differences were the final column hint and JSON context.

The compiler binds a DECLARE block in a void PL/pgSQL function to named
parameters and typed local slots. Only the selected IF, ELSIF or ELSE arm
runs. Local values start as NULL on each call. NOTICE arguments use the
session output format and the transaction's existing notice queue.

Blocks accept bounded assignments, scalar expressions and notices.
Loops, initialized declarations, writable arguments and arbitrary SQL
statements are outside this path. The statement and nesting budgets apply,
with up to 128 total slots and a 32 MiB value budget.
