# Storing pg_node_tree

The partition bound field in pg_class is a pg_node_tree column. PostgreSQL
permits storing this type and rejects external text input. Squeal now
preserves null bounds and internal default and generated expressions on disk.
Its expressions are local deparsed representations. It cannot read serialized
PostgreSQL parse trees.

Run `cargo build && python3 tests/column_functions.py && python3 tests/init_privs.py`
in nix-shell. The 73 metadata comparisons cover node columns, nulls, text
rejection, default expression copying and pg_get_expr. Restart checks reopen
the copied columns and the complete pg_class projection. The 39 privilege
comparisons include repeated checks after restart.
