# Schema-specific table defaults

A named creator can grant or revoke ALL on future tables for another named role
in one schema. Both must be non-bootstrap roles. The catalog stores role and
schema OIDs and checks creator membership before a change. Table and view
creation copies matching rights into the relation ACL. Existing relations
keep their own grants after a default changes.

REASSIGN OWNED leaves creator defaults intact. DROP OWNED clears defaults
involving its roles. Dropping the schema removes its defaults. Other schema
lists, privilege lists, grant options and object classes remain out of scope.

Run `python3 tests/default_privileges.py` after building squeal. The paired
PostgreSQL 18.7 test covers 30 observations including restart, rollback,
schema isolation, reassignment, ACL output and cleanup.
