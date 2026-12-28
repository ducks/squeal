# Database ACL updates

The binder supports makeaclitem for individual privilege names and array_fill
for one-dimensional ACL arrays. A superuser can update datacl on SQL-created
databases. The validated candidate catalog enforces 16 MiB of total stored ACL
text. Startup stores remain read-only. Quoted ACL role names and applying
these ACLs to network connections are outside this slice.

cargo build --bin squeal and python3 tests/database_acls.py matched ten
PostgreSQL 18.7 checks, including rollback and element bounds. The unchanged
database script passed pg_regress after creating its in-place tablespace
using the two setup commands from test_setup. make lint passed.
