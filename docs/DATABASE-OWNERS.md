# Database ownership

SQL-created database entries are durable, non-connectable empty databases.
Connections still require startup provisioning, which pg_database distinguishes
through datallowconn. The catalog records the owner, connection limit and
tablespace and checks role dependencies and permissions during transfers.
The supported template is empty with UTF8 encoding and C locales.

cargo build --bin squeal followed by python3 tests/database_owners.py matched
25 checks against PostgreSQL 18.7. The checks compare command and data frames
and SQLSTATE. They omit ParameterStatus messages on role switches because
Squeal does not yet emit the is_superuser status change. Running python3
tests/owned_relations.py matched 48 observations. make lint passed. Direct ACL
rewrites are outside this slice.
