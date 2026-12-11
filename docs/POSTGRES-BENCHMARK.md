# PostgreSQL speed comparison

`make bench-compare` builds Squeal in release mode and runs the supported SQL
workloads against Squeal and the pinned PostgreSQL reference. The reference
installation must already exist (`make build-reference`).

The comparison uses identical deterministic rows and SQL through one persistent
TCP connection per engine, with TCP_NODELAY and simple-query messages. There is
no client process launch per query. Every result is checked. Read workloads are
warm point filters, bounded filtered results, and ordered LIMIT results. Neither
engine has indexes on the benchmark table, so the point filter is a sequential
scan, not an indexed lookup benchmark.

Writes are measured separately as explicit transaction batches with durable
storage enabled on both engines. Whole-batch and COMMIT latency are distinct.
The seeded read table remains in the database during writes, including in
Squeal's full checkpoints. WAL encoding depends on the recorded binary version;
current Squeal uses row deltas. Acknowledged rows are verified after killing and
restarting each engine. This checks process-crash recovery, not power-loss
durability or device cache behavior.

Raw timing samples and metadata belong with the report. Record engine order,
build hashes, revision, dirty state, PostgreSQL settings, filesystem and host
conditions. Process-tree PSS is preferable for comparing resident memory;
summing RSS counts PostgreSQL's shared pages more than once. Memory snapshots
are observations at named stages, not peak memory measurements.

This is a small local workload comparison. It does not measure concurrent
clients, indexes, joins, a working Discourse request path, cold caches, query
planning breadth or production scalability. Ratios apply only to the measured
workload and build. PostgreSQL performs substantial work that Squeal does not
implement yet; a faster result in this subset is not broad database parity.

## Initial measured results

These are the original baseline measurements. The subsequent
[read performance pass](READ-PERFORMANCE.md) records a balanced before/after
comparison with materially faster single-table scans.
The [incremental WAL pass](INCREMENTAL-WAL.md) records subsequent durable-write
improvements with full checkpoints still enabled and six balanced rounds.
The [commit performance pass](COMMIT-VALIDATION-PERFORMANCE.md) records later
validation/encoded-size reuse and the remaining PostgreSQL gap.

AMD Ryzen 9 7940HS, local Linux filesystem reported as `ext2/ext3`, optimized
Squeal and PostgreSQL 18.7 builds. Three alternating-order rounds, 100 measured
queries per read workload per round after ten warmups, and twenty transactions
of ten individual INSERTs per write round. P50 uses pooled samples and the
nearest-rank definition. Lower latency is better.

| Seed rows | Workload | Squeal p50 ms | PostgreSQL p50 ms | Squeal / PostgreSQL |
| ---: | --- | ---: | ---: | ---: |
| 1,000 | Point filter, sequential scan | 0.266 | 0.075 | 3.53x |
| 1,000 | Filter + ORDER BY + LIMIT 20 | 0.377 | 0.199 | 1.89x |
| 1,000 | ORDER BY DESC + LIMIT 20 | 0.426 | 0.280 | 1.52x |
| 1,000 | Transaction with ten INSERTs | 1.347 | 0.665 | 2.03x |
| 1,000 | COMMIT only | 0.795 | 0.232 | 3.42x |
| 10,000 | Point filter, sequential scan | 2.218 | 0.325 | 6.83x |
| 10,000 | Filter + ORDER BY + LIMIT 20 | 2.527 | 0.481 | 5.25x |
| 10,000 | ORDER BY DESC + LIMIT 20 | 3.049 | 1.097 | 2.78x |
| 10,000 | Transaction with ten INSERTs | 4.176 | 0.612 | 6.82x |
| 10,000 | COMMIT only | 2.805 | 0.236 | 11.87x |

| Seed rows | Metric | Squeal | PostgreSQL |
| ---: | --- | ---: | ---: |
| 1,000 | Durable inserted rows/second, measured wall time | 6,564 | 13,898 |
| 10,000 | Durable inserted rows/second, measured wall time | 2,173 | 13,889 |
| 1,000 | Process-tree PSS after final write round | 4.21 MiB | 27.87 MiB |
| 10,000 | Process-tree PSS after final write round | 15.53 MiB | 29.20 MiB |

PostgreSQL is faster on every measured workload here, with a widening gap as
the seed table grows. Squeal uses less resident memory in these snapshots.
No engine optimization was made to improve these measurements. The results
identify a profiling baseline; they do not isolate the cause of each gap.
Both engines returned the expected rows and recovered the final acknowledged
rows after SIGKILL at both sizes.

Reproduce through `nix-shell --run 'make bench-compare'`, or run the second size
with `nix-shell --run 'python3 scripts/bench-compare.py --rows 10000'` after the
release build. Raw samples, hashes, settings and exact commands are linked from
[milestone evidence](../evidence/milestones/012-postgres-speed-comparison.json).
