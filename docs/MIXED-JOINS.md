# Join permanent and session tables in a read snapshot

Thirteen PostgreSQL comparisons cover both input orders, visible writes in a transaction, rollback and name shadowing. Only direct joins of two distinct base relations in the public search path support mixed sources. Writes and ambiguous shadowed names are rejected.

Run `cargo build --bin squeal && python3 tests/mixed_joins.py` and
`make lint test` inside nix-shell.
