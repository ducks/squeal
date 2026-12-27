# Schema grants

GRANT and REVOKE support ALL, USAGE and CREATE on one schema for PUBLIC.
The three-argument has_schema_privilege function accepts the role name
public, schema name and comma-separated privilege names. The result is
true if any requested privilege is present. PUBLIC has no grant options.
User-created schemas start without PUBLIC privileges. The public schema
starts with USAGE.

Privileges are transactional catalog metadata. Squeal sessions still use
owner-level access. The server does not authenticate named users or enforce
role separation. Do not rely on grants to restrict client access.

`nix-shell --run 'cargo build --bin squeal && python3 tests/schema_grants.py'`
matched 24 PostgreSQL observations plus both schema checks after restart.
