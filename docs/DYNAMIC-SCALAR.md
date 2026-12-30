# Dynamic scalar expressions in PL/pgSQL (465)

The supported function declares one text local, executes a command
expression INTO that local, returns it, and handles WHEN OTHERS by
returning SQLERRM. The interpreter parses the command on each call.
Accepted commands select one expression built from literals, built-in
casts, arithmetic, comparisons and concatenation. Values use the caller's
output settings. NULL results stay NULL. Data exceptions (SQLSTATE class
22) become error text in this handler.

This is a limited procedural subset. Unsupported expressions and commands,
resource limits, cancellations and other error classes propagate. Relation
access, multiple commands, calls inside the dynamic expression, maintenance
execution and other handler forms are unsupported. Command limits are
16 KiB and 256 tokens. Expression checks bound depth at 24 and the normal
SQL function depth and work budgets also apply.

Run in the project Nix shell with PostgreSQL 18.7 prepared.

```sh
cargo build --bin squeal && python3 tests/dynamic_scalar.py
make lint
```

All 22 comparisons matched, including the original interval function
and its four Cartesian arithmetic queries. Native checks covered a
restart, rejected relation reads, extra statements, nested calls and an
oversized command. Strict lint passed with Rust 1.86 and 1.99.1.
An unchanged pg_regress run passed test_setup and interval together.
The complete schedule determines the qualified count.
