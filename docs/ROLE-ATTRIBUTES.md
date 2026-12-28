# Role attributes

CREATE and ALTER ROLE or USER store the independent boolean attributes exposed
by pg_authid. The pg_roles view uses those values with the password masked.
The bootstrap identity remains fixed. Trust authentication and the existing
limited SET ROLE permission scope are unchanged. These metadata changes do
not provide enforcement for replication, row security or database creation.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/role_attributes.py`,
`python3 tests/schema_roles.py` and `python3 tests/psql_policies.py`.
The standalone PostgreSQL 18.7 pg_regress invocation with `--use-existing roleattributes`
matched the unchanged expected output without setup. The paired test checks the
two catalog representations across rollback, conflict errors and restart.
