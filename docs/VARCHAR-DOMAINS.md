# Varchar domains

Unconstrained domains over varchar keep a distinct catalog identity and
use the base type in query results. Equality and ordering use text operators.

Run `cargo build --bin squeal && python3 tests/varchar_domains.py` to compare
14 observations with PostgreSQL 18.7, including restart of the native server.
Length modifiers and domain constraints remain outside this scope.
