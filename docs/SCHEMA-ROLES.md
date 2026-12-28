# Schema roles

CREATE ROLE accepts SUPERUSER and NOSUPERUSER independently of LOGIN
and CREATEROLE. Missing flags in older role records default to false.
The bootstrap session can SET ROLE to a created superuser, read supported
catalogs using simple queries and create a schema. Role identity follows
the stored OID and the active transaction. RESET ROLE restores the
session identity.

Run `make lint test` and
`cargo build --bin squeal && python3 tests/schema_roles.py && python3 tests/security_labels.py && python3 tests/maintain_every.py`
inside the project Nix shell. PostgreSQL 18.7 matched all 17 schema role
observations, including a conflicting option error, pg_authid flags,
pg_attribute reads and rollback. Native restart checks cover both role
flags and restrictions on ordinary roles. The security label and
maintenance tests passed 56 and 44 checks respectively.

This slice keeps the existing restrictions on role switching. It provides
no role membership graph, general authorization, additional login
mechanisms or switched extended query support. Ordinary switched roles
receive 0A000 for unsupported access. The unchanged create_schema.sql
still requires schema authorization, nested elements and DROP SCHEMA.
