# CREATE SCHEMA under SET ROLE

The database CREATE check honors SUPERUSER on the active role. Membership
can convey explicit grants, but cannot convey the superuser flag.
The 18 paired observations in tests/schema_roles.py include creation by a
superuser, SQLSTATE 42501 for a reader, and rollback. The reader remains
denied after a Squeal restart.
