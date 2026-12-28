# Document transaction-local predicate locks

Sixteen paired observations exercise session identity, direct CTID read targets, repeated access, rollback and ordinary isolation. Read targets are local to simple direct scans. The transaction database mutex serializes writers. There is no concurrent SSI conflict graph.

Run `cargo build --bin squeal && python3 tests/predicate_locks.py` and
`make lint test` inside nix-shell.
