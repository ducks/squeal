# Grouped table drops

Run `cargo build --bin squeal && python3 tests/drop_tables.py` inside
`nix-shell`. Thirty observations matched PostgreSQL 18.7 on append and
preallocated storage, including catalog contents after a restart.

DROP TABLE resolves all targets before deletion. Tables in the same list
can refer to one another through inheritance, foreign keys and defaults
that use owned sequences. Dependencies from surviving tables and views
still block deletion. Each target is checked against live session queries.
Duplicate targets are removed once. Rollback restores the group.

A single statement can name up to 1024 tables, all persistent or all
temporary. RESTRICT is supported. CASCADE, IF EXISTS and mixed temporary
and persistent drops remain unsupported.
