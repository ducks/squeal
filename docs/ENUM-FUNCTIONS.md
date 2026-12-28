# Enum function signatures

Scalar SQL and PL/pgSQL functions bind concrete enum types by identity.
An anyenum argument accepts an enum, and multiple such arguments require a
common concrete enum type. Concrete overloads take precedence. The existing
scalar expression and function execution limits apply. General PL/pgSQL
control flow and non-enum polymorphic PL/pgSQL are outside this change.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/enum_functions.py`
and `python3 tests/domain_functions.py`. Compare overload selection, invalid
calls, NULLs, rollback and restart to PostgreSQL 18.7.

The paired scripts matched 23 enum function observations and 25 domain
function observations. Running `PYTHONPATH=tests python3 /tmp/run-with-setup.py enum`
matched the function section of enum.sql. Differences remained for constrained
domains and unqualified EXISTS in the cleanup query.
