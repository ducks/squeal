# In-place tablespaces

The session setting allow_in_place_tablespaces defaults to off. Enabling it
allows an empty LOCATION for a named local tablespace. Squeal persists the
identity and each table's explicit TABLESPACE assignment in the database's
existing WAL and checkpoints. Table contents remain in the local database
store. All placement is logical and scoped to one database. External
locations, options, cross-database tablespaces and filesystem moves are
unsupported.

Use pg_tablespace.oid and pg_class.reltablespace to inspect membership.
DROP TABLESPACE rejects nonempty spaces. Both create and drop are prohibited
inside explicit transactions. A session reset does not remove existing spaces.

`nix-shell --run 'cargo build --bin squeal && python3 tests/tablespaces.py'`
matched 20 PostgreSQL 18.7 observations plus table membership and row data
checked again after restart.
