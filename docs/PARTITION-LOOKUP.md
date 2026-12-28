# Partition lookup and VALUES arms

Run `cargo build --bin squeal && python3 tests/partition_lookup.py && python3 tests/in_subqueries.py && python3 tests/union.py`
inside `nix-shell`. The probes matched PostgreSQL 18.7 on 35 lookup
observations, 58 membership and existence checks and 79 UNION comparisons.

pg_partition_ancestors uses the statement snapshots of pg_class and
pg_inherits. Only relations marked as partitions or partitioned roots
qualify. In particular, ordinary inheritance yields no rows. The native
engine cannot yet create declarative partitions, so the differential
checks cover empty ancestry, missing names, numeric OIDs, NULL, repeated
binds and the UNION fallback. Positive partition trees are unverified.

The set function works in FROM or as a sole target without FROM or WHERE.
VALUES arms use the existing limit of 16 literal rows with consistent
column types. OID and regclass membership compare the same object identity.
