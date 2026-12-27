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

Aggregate comparisons now reach the allocation scan. The first combined
standalone run at 5f2dd34 failed before scanning because COUNT in a comparison
was rejected. The expanded checks passed 20 NUMA observations and 69 aggregate
comparisons with `cargo build --bin squeal && python3 tests/sum.py && python3 tests/numa.py`.
