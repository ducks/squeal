# Table identity and rename diagnostics

ALTER TABLE RENAME TO checks the source owner and schema privileges before
publishing a new name. A collision, including a request to reuse the same
name, leaves the original table and its contents intact. The command stages
the catalog change, retains the relation OID and updates column qualifiers,
child inheritance links and sequence ownership. Stored regclass values,
views, comments and indexes continue to refer to the original heap when
a new table takes its old name.

The executor restricts renames to ordinary public heaps. It rejects temporary
targets and shadowed names, partitioned relations, typed tables,
materialized views and other relation kinds. System catalog shadowing
remains unsupported. Recursive column renames check descendants before the
root, matching PostgreSQL's first reported conflict. DROP INDEX identifies
the missing object as an index.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/relation_rename.py && python3 tests/inherited_columns.py'
```

The differential test uses the four inheritance definitions from the
pinned PostgreSQL 18.7 test_setup.sql and compares the nine relation
lookup and conflict diagnostics from errors.sql. It checks SQLSTATE,
message, position, visible columns and rows. The test also covers
transaction rollback, name reuse, dependent objects and process restart.
This is separate from a full upstream file result.

Each append WAL and preallocated checkpoint run matched 68 rename observations
and 136 inherited column observations. The separate Squeal checks rejected
a rename against a temporary table shadowing a public heap and rejected a
checkpoint with conflicting inherited slots. Missing index tests include
an explicit schema and an empty search path.
