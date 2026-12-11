# Commit validation performance

The incremental-WAL baseline profile still spends substantial CPU time validating
unchanged stored rows. The measured workload is 400 durable transactions of ten
INSERTs beside an unchanged 10,000-row table. Validation and stored-value checks
account for about 23% of self CPU samples; allocator, serialization and encoded
length work remain additional costs. Samples do not measure time blocked in sync.

## Reusing validation safely

Immutable row collections now retain one successful row-validation proof keyed
by the exact ordered column types, including typmods, and NOT NULL column indices.
Matching immutable values do not need another row-width/type/NOT NULL scan.

- Append invalidates the writer's proof before modifying its values. Shared
  snapshots keep their original rows and proof.
- Deserialization starts without a proof. WAL and checkpoint input therefore
  goes through row validation before any result can be reused.
- Changed types, precision, column count or NOT NULL rules require full row
  validation. At most one schema proof is retained; mismatches cannot replace it.
- Table/column metadata, defaults, ownership, sequence state, relation identities,
  row-count limits and total logical memory charges are still checked on every
  catalog validation. Sharing does not discount a table's logical payload.
- Only successful row scans record a proof. No proof is persisted on disk.

Four focused tests exercise schema/typmod/width mismatches, added NOT NULL rules,
invalid appended values, independent snapshots, deserialized corruption, metadata
validation and aggregate budgets involving shared rows. The existing real storage,
crash, SQL and client suites exercise the full commit and recovery paths.

The intermediate profile then identified encoded-size serialization as a
remaining CPU cost. Row collections retain a measured prefix's exact JSON size
across appends. Size calculation serializes only the new suffix, adjusts array
brackets/commas and caches the resulting total. Only append can mutate stored
rows; replacement and deserialization start without a measured prefix. The
128 MiB full-checkpoint bound remains exact. A fifth test compares incremental
sizes against full serialization through empty/warm collections, multiple
appends, escaped strings, bytea, JSONB, arrays, float bits, snapshots and recovery.

WAL bytes, full checkpoints, sync-before-acknowledgement and poisoning on storage
failure are unchanged. The change is validation reuse, not weaker accepted data
or relaxed durability. It does not add concurrency or SQL compatibility.

## Measurements

Qualification passed 1,725 SQL differential statements, 207 Rust tests,
19 Python tests, 78 storage/fault tests and all wire, settings, transaction and
real ActiveRecord checks. Whole upstream remains 2/235, not rerun here.

The validation-only intermediate candidate and its profile are retained. That
comparison measured a 1.84x full-batch gap to PostgreSQL at 10,000 background rows;
the final comparison also includes incremental encoded sizing. Separate runs have
different host conditions, so compare binaries within each balanced run rather
than subtracting absolute latencies across runs.

Final results use optimized binaries, six balanced engine-order permutations,
100 ten-row transactions per engine per round, and full checkpoints every 16
commits. PostgreSQL fsync, synchronous_commit and full_page_writes remain enabled.
Values are pooled nearest-rank p50 milliseconds. The row count describes an
unchanged background table; the written table grows to 1,000 rows per round.

| Background rows | Measurement | Before | After | PostgreSQL | After / PostgreSQL |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | Full durable batch | 1.234 | 1.165 | 0.733 | 1.59x |
| 1,000 | COMMIT | 0.658 | 0.586 | 0.251 | 2.33x |
| 10,000 | Full durable batch | 1.994 | 1.243 | 0.801 | 1.55x |
| 10,000 | COMMIT | 1.287 | 0.607 | 0.269 | 2.26x |

At 10,000 background rows, full-batch latency fell about 38% and COMMIT latency
about 53%. Both improved in all six rounds; full-batch before/after ratios ranged
from 1.41x to 3.13x. The smaller catalog showed a modest 6% pooled batch improvement,
with individual rounds near break-even. Read results were mixed; no read
improvement is claimed. The shared host remains noisy and these are workload
observations, not guaranteed speedups or database-wide parity.

All benchmark engines and both profiled binaries recovered acknowledged data
after SIGKILL. The final profile shifts the remaining CPU work toward allocation,
copying and serialization; it does not measure sync wait time. Profile hashes,
raw samples, intermediate artifacts and exact commands are recorded in
[milestone evidence](../evidence/milestones/016-commit-validation-perf.json).

Changed tables still copy rows and scan them for validation and append detection.
Checkpoints still serialize the full catalog. These remain
possible follow-up targets, subject to another profile.
