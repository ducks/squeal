# Local foreign table metadata

The bootstrap role can create a foreign-data wrapper without a handler,
a named server for it and foreign tables in public. This metadata is
part of the transactional catalog and follows savepoints, rollback and
recovery. Foreign tables share the relation OID allocator. pg_class
reports kind f and pg_attribute reports declared columns in order.

No connection is opened. A read or insert fails with SQLSTATE 55000
because the wrapper has no handler. Dropping a referenced server or
wrapper reports its dependencies. Drop foreign tables before the server
and drop the server before the wrapper.

This slice accepts integer, boolean, text, date and UUID columns.
It does not cover handler modules, options, mappings, grants, CASCADE,
the dedicated foreign object system catalogs or remote execution.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && cargo build --bin squeal && python3 tests/foreign_ddl.py'
TMPDIR=/tmp nix-shell --run 'for t in catalog_sanity regclass_in class_validation; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; make lint'
```

On both WAL layouts 51 observations matched PostgreSQL 18.7, including
duplicate names, dependency errors, savepoint and transaction rollback,
catalog columns, restart and no-handler diagnostics. Catalog sanity,
regclass membership and class validation also passed, along with lint.
The COPY FREEZE check is separate from these DDL comparisons.
