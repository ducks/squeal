# Named role defaults

Slice 257 supports ALTER ROLE SET search_path and RESET search_path for a
single lower-case schema identifier. PostgreSQL allows the named schema to
be missing. A role may change its own default. Other changes require role
administration privileges.

The setting persists with the role and appears in pg_roles.rolconfig as a
text array. SET ROLE leaves the session setting unchanged, as in PostgreSQL.
Squeal currently accepts bootstrap logins only, so applying a nonbootstrap
role's settings on direct login is outside this slice. Database-specific
overrides and multi-component paths remain unsupported.

## Reproduction

Use the pinned PostgreSQL 18.7 shell.

```sh
cargo build --bin squeal
python3 tests/role_search_path.py
RUST_MIN_STACK=8388608 make lint test
```
