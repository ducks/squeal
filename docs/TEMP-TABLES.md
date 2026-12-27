# Session-local tables

Simple queries can create tables using `CREATE TEMP TABLE` or
`CREATE TEMPORARY TABLE`. Unqualified table names resolve first in that
session's temporary catalog. Use `public.name` for a permanent table or
`pg_temp.name` for the temporary one.

Each transaction and savepoint captures private catalog state alongside
the durable working copy. Commit installs the private copy in the session
after any persistent changes succeed. A rollback discards the private
changes. Disconnect destroys the catalog. Temporary rows and relation
definitions never enter the shared catalog, checkpoint or WAL.

A statement can use either private or permanent tables. Cross-catalog
joins and transfers, indexes and other dependent DDL on temporary
tables, COPY and extended-protocol references to temporary tables
return 0A000. Prepared statement lookup checks for new shadowing.
Temporary PostgreSQL namespace metadata, regclass resolution and ON
COMMIT clauses are outside this implementation. Explicit transactions
still use the existing database-wide transaction lock.

## Verification

Run in the Nix shell with the pinned PostgreSQL 18.7 reference.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/temp_tables.py
~~~

The focused test compares 37 observations across two simultaneous
sessions and a reconnect. It checks both WAL layouts for private table
names and sentinel values, then restarts and checks the persistent rows.
The unchanged varchar regression passed in pg_regress after running
the permanent VARCHAR_TBL definition and insert from test_setup.sql.
