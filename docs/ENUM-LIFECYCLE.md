# Enum identity and renames

An enum rename preserves its type, array and label OIDs. Label changes update
the stored display text in scalar and array rows and constant defaults while
retaining the comparison key. Affected indexes are rebuilt before the staged
catalog is validated. ADD VALUE compares the working type OID to the committed
registry, including after a rename within the transaction.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/enum_lifecycle.py`
and `python3 tests/enum_add_value.py`. PostgreSQL 18.7 matched 45 lifecycle
observations and 82 insertion checks, including restart and rollback.

The unchanged `test_setup enum` run via `PYTHONPATH=tests python3 /tmp/run-with-setup.py enum`
matched the type changes. Other differences remain in constrained enum
domains, PL/pgSQL overloads, inline foreign keys and an unqualified EXISTS
correlation. DROP TYPE supports individual enums with RESTRICT. CASCADE,
IF EXISTS and renaming non-enum types are outside this change.
