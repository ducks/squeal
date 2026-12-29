# Delegated relation ownership

Slice 253 applies role membership to ownership changes. ALTER OWNER checks
privileges on the current owner independently from the ability to SET ROLE to
the target. REASSIGN OWNED validates both roles before updating supported
objects. Ownership of indexes follows the table. For public relations,
pg_class reports the owner. The pg_namespace view of empty schema ownership
uses the same role identities.

Stored views may use pg_catalog.pg_class as a source. It has a fixed catalog
identity and its rows are resolved at execution. Switched roles may create
such views and ordinary public tables with schema CREATE. Schema creation with
explicit authorization checks database CREATE and role permissions. Supported
ADD COLUMN applies to empty tables with primitive nullable columns. Public
REVOKE ALL on a table removes the supported public SELECT grant.

This slice supports public tables and views, operators and empty user schemas.
It does not model full privileges on functions, sequences or other databases.
DDL under a switched role remains limited. General DML authorization requires
further work.

## Reproduction

Use PostgreSQL 18.7 with the pinned Nix environment.

```sh
cargo build --bin squeal
python3 tests/owned_relations.py
python3 tests/role_membership.py
make lint test
```

For the unchanged regression use a fresh regression database, pinned reference
module and data directory under LC_ALL=C and TZ=UTC. The setup script supplies
the public CREATE grant needed for unprivileged table creation.

```sh
pg_regress --use-existing --dbname=regression --host=127.0.0.1 --port="$PORT" --user=squeal_regress --encoding=UTF8 --bindir="$BINDIR" --inputdir="$REGRESS" --expecteddir="$REGRESS" --outputdir="$OUT" --dlpath="$MODULE_DIR" test_setup create_role
```

Both unchanged scripts passed. The differential suite matched 48 observations
across ownership changes, role switches, failed transfers, rollback and restart.
The view over pg_class was queried on both connections.
