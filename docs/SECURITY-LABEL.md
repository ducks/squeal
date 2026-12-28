# Security label diagnostics

Spec 126 supports SECURITY LABEL on roles, tables, views, sequences,
domains and types. Squeal has no label providers. Named and default
provider resolution fails with SQLSTATE 22023 before target lookup, as
it does on a PostgreSQL server without a loaded provider.

CREATE USER and CREATE ROLE persist login and role creation flags.
The bootstrap user can transfer ordinary tables without indexes, grants
or owned sequences. pg_authid and pg_class expose role and owner OIDs.
A role owning a table cannot be dropped. These roles are database-local
catalog objects and do not change connection authentication. Membership,
passwords and general privilege enforcement remain unsupported.

Public domains over text have independent scalar and array OIDs and
retain the base type's input and collation behavior. This slice supports
unconstrained domains and restrictive drop. Domain constraints, defaults
on the domain itself and cascading drop remain unsupported.

## Verification

Run `cargo build --bin squeal && python3 tests/security_labels.py` with
the pinned PostgreSQL 18.7 reference. All 56 comparisons matched, including
metadata and error fields, transaction rollback, restart, domain arrays
and object dependencies. Existing privilege, information schema domain,
regtype and enum insertion comparisons also passed.

The unchanged standalone security_label regression passed. The probe
used a fresh Squeal database named regression. Set REF to the PostgreSQL
reference build and PORT to the server port.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing security_label
```
