# Concurrent index builds

CREATE INDEX CONCURRENTLY builds from a snapshot on a worker with the
publication lock released. A generation change causes one rebuild under
the lock, after checking relation identity. A failed build leaves no
published descriptor. The native engine does not retain an intermediate
invalid index. Explicit transaction blocks reject this command.

The pg_indexes view derives rows from registered bootstrap keys and user
indexes in the public namespace. Native indexes have no independent
tablespace, clustering or explicit replica-identity setting.

Run `cargo build --bin squeal && python3 tests/index_maintenance.py` to compare
concurrent builds, transaction rejection, catalog reads and REINDEX with
PostgreSQL 18.7, including native restart.
