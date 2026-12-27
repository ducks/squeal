# Initial and current privileges

Squeal derives initial ACLs from its registered catalog relations and the
pg_catalog and public namespaces. These appear in pg_init_privs as initdb
entries with objsubid zero. This covers a subset of PostgreSQL 18.7 objects.
There are no entries for user tables or extensions.

The first session to use a database supplies its bootstrap role name.
pg_authid exposes oid, rolname and rolsuper for that role. The name persists
with explicit grants. A database without stored grants takes its role from
the first session after restart. This is a single-role metadata model.
Startup names are unverified and grants do not enforce access control.

GRANT SELECT and REVOKE SELECT accept CURRENT_USER for the bootstrap role on
pg_proc, pg_authid and public tables. A column list targets individual
attributes. Squeal uses PostgreSQL attribute numbers for the exposed catalog
columns. Revoking relation SELECT clears column SELECT grants too. The
current ACLs appear as aclitem[] text output in pg_class.relacl and
pg_attribute.attacl. There is no general aclitem parser or operator support.
Changes use the normal transaction and recovery paths, leaving pg_init_privs
unchanged. Dropping a table removes its grants by OID.

## Verification

Run within the development shell.

```sh
make lint test
cargo build --bin squeal
python3 tests/init_privs.py
python3 tests/schema_grants.py
python3 tests/column_catalogs.py
python3 tests/pg_class.py
```

The differential test compares 36 observations against PostgreSQL including
column type metadata, grants, revokes, errors, rollback, restart and table
replacement. It also checks rejection of unsupported grantees.

For the standalone upstream run, use a fresh Squeal store with database
regression, REF pointing to the reference build root and PORT set to the
server's loopback port.


```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing init_privs
cmp "$OUT/results/init_privs.out" "$TESTS/expected/init_privs.out"
```

The standalone output matched byte for byte with SHA-256
`053536851c5c54c19b2024c96c68d0ba99cd95be674da449213b82421007a6ea`.
