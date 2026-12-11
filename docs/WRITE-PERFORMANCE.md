# Write performance pass

The first durable-write profile showed substantial CPU time in whole-catalog
serialization, row cloning/allocation, and INSERT's repeated traversal of all
stored values to compute its memory budget. This slice addresses the latter two.
Full catalog validation, serialization, checksums, WAL syncs and checkpoints
remain unchanged.

## Implementation and contracts

Stored row collections share immutable data through `Arc`. Cloning a catalog or
retaining a SELECT snapshot copies metadata and shares those rows. The first
append to a shared collection copies that table's rows. Unchanged tables stay
shared. This is copy-on-write within the existing serialized transaction model,
not MVCC or a new concurrency model.

The row collection owns an exact logical byte count alongside its values. Only
append can mutate it, updating both together. There is no mutable slice access.
INSERT and DDL budget checks sum the per-table counts instead of traversing all
stored values again. They still charge the full logical payload even when rows
are physically shared. Per-value validation at durable commit and recovery is
unchanged.

Serialization emits the same row arrays as before. Byte counts and pointers are
not stored, and deserialization recomputes counts from the decoded values.
Recovery still rejects invalid types, catalog shapes and over-budget data.
There is no disk-format migration or durability setting change.

Four focused tests cover independent snapshot branches, original row-array
encoding, reconstructed budgets, failed multirow INSERT, discarded working
catalogs, and budget enforcement involving an unrelated table. Existing portal,
COPY, transaction, sequence and storage tests cover the surrounding behavior.

## Measurement

`scripts/profile-reads.py --workload writes --queries 400` profiles 400 durable
transactions of ten INSERTs each alongside an unchanged 10,000-row table. It
verifies all inserted rows before and after SIGKILL/restart. CPU sampling is
separate from latency benchmarking and does not measure time blocked in fsync.

The balanced benchmark runs the retained old optimized binary, new optimized
binary and pinned PostgreSQL 18.7 in all six engine-order permutations. Both
Squeal binaries use checkpoints every 16 commits; PostgreSQL fsync,
synchronous_commit and full_page_writes remain enabled. Each engine recovers
its acknowledged writes after SIGKILL.

Each round uses 100 measured transactions of ten INSERTs, plus the existing
read workloads. The write table grows from zero to 1,000 rows per round. The
row counts below describe the separate unchanged table carried in the catalog.
Values are pooled nearest-rank p50 milliseconds from 600 transactions per engine.

| Unchanged rows | Measurement | Before | After | PostgreSQL |
| ---: | --- | ---: | ---: | ---: |
| 1,000 | Full durable batch | 1.579 | 1.422 | 0.676 |
| 1,000 | Outside COMMIT | 0.603 | 0.460 | 0.438 |
| 10,000 | Outside COMMIT | 1.637 | 0.769 | 0.419 |

Outside-COMMIT time is each batch's duration minus its own COMMIT latency,
then summarized. It includes BEGIN, ten INSERTs, client/network and validation
overhead; it is not a CPU-only metric or a complete durable transaction.
It improved in every round at both sizes: pooled speedups of 1.31x and 2.13x.
At 1,000 unchanged rows, complete durable batches improved in every round,
with a pooled speedup of 1.11x.

At 10,000 unchanged rows, pooled full-batch medians were 12.134 / 5.983 / 0.707 ms
before/after/PostgreSQL, but per-round before/after ratios ranged from 0.22x to
4.87x. COMMIT latency dominated that variation. The apparent 2.03x overall win
is not a reliable performance claim. No COMMIT-only or read improvement is
claimed. Balanced ordering does not eliminate shared-host storage noise.

The after-profile still shows catalog validation, serialization/copying and
checksumming as major CPU costs. CPU samples do not establish fsync latency.

Qualification passed 1,725 SQL differential statements, 199 Rust tests,
19 Python tests, 71 storage/fault tests and all wire, settings, transaction and
real ActiveRecord checks. All benchmark engines recovered acknowledged rows
after SIGKILL/restart. Whole upstream files remain 2/235, not rerun here.

Raw samples, profile hashes, per-round ratios, source hashes and commands are in
[milestone evidence](../evidence/milestones/014-write-execution-perf.json).

```sh
nix-shell --run 'cargo build --release --bin squeal'
nix-shell --run 'python3 scripts/bench-compare.py --rows 10000 --rounds 6 --write-transactions 100 --baseline-binary /path/to/squeal-before'
```

## Remaining costs

Each durable commit still validates, serializes, hashes and writes the whole
catalog, including unchanged tables. Mutating a table shared with the committed
catalog or an open portal still copies that table. This slice does not solve
write amplification. Incremental WAL needs a separate format/recovery design
and fault qualification.

The next functional Discourse gate remains CURRENT_TIMESTAMP/now() expressions
and defaults, followed by faithful import/replay. These measurements do not add
SQL compatibility or qualify a Discourse boot.
