# NUMA capability

Squeal has no libnuma backend or NUMA-aware shared buffer pool.
`pg_numa_available()` returns false. The catalog view
`pg_shmem_allocations_numa` and the table function
`pg_get_shmem_allocations_numa()` expose name (text), numa_node (integer)
and size (bigint). Binding the source succeeds. Requesting rows raises XX000
as on a PostgreSQL build without libnuma. No hardware counters are sampled.

The view OID 12138 was observed on the pinned 18.7 installation. View access
control and NUMA-enabled installations remain outside this implementation.

`nix-shell --run 'cargo build --bin squeal && python3 tests/numa.py'`
matched 16 observations including schema-qualified queries, the catalog
identity, LIMIT 0 and scan errors. `make lint test` passed.
