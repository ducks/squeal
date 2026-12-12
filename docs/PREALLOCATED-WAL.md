# Preallocated WAL

New durable stores use initialized WAL capacity with a checked logical end.
Records still contain the same validated catalog deltas and checksums. The WAL
container changes; SQL semantics, checkpoint frequency and acknowledgement
ordering do not.

## Format and ordering

The `SQWAL002` header is 96 bytes:

| Offset | Size | Value |
| --- | ---: | --- |
| 0 | 8 | `SQWAL002` |
| 8 | 32 | Database name hash |
| 40 | 8 | Base sequence covered by the durable checkpoint, or zero |
| 48 | 8 | Last included record sequence |
| 56 | 8 | Logical end offset |
| 64 | 32 | SHA-256 of bytes 0 through 63 |

Integers are big-endian. Records begin at byte 96. Empty WAL means logical end
96 and base equals last sequence. Otherwise records must form the complete
sequence from base+1 through last, ending exactly at the logical end. The
checkpoint sequence must fall between base and last. Every record, including
records already covered by a checkpoint, is decoded and validated.

The initial allocation is 1 MiB. When a record exceeds current capacity, the
writer zero-fills the file to the next 1 MiB boundary and syncs that initialization
before using it. This is actual written space, not a sparse extension or
KEEP_SIZE reservation. Allocation errors poison the directory and never produce
successful command completion. The existing record/catalog size limits remain.
Capacity stays at its high-water size; shrinking it is not part of this slice.

For each commit, the writer writes the complete record at the old logical end,
updates the checksummed boundary, then calls `sync_data()` on the same file.
Only afterward can the new catalog be published and the command acknowledged.
There is one commit sync, covering both records and boundary metadata. File
creation, capacity growth and directory installation retain full syncs.

After a checkpoint file is synced, installed and its directory synced, WAL reset
sets base/last to the checkpoint sequence and logical end to 96, then syncs the
WAL. Physical capacity is retained. No background recycling or segmented files
are introduced. Capacity grows in place; there is no segment rollover to race
with recovery. The historical `after_wal_truncate` fault point and profile names
now mean logical reset on this format and physical truncation on legacy files.

## Recovery and failure behavior

Recovery validates the header checksum and bounds before trusting the logical
end. It replays only the declared interval. Unused capacity may contain zeros,
an unacknowledged attempted write, or records covered by a durable checkpoint.
None of those bytes becomes a record just because it resembles a valid frame.
New writes overwrite them from the checked logical end.

An interrupted capacity extension does not change that end. Recovery syncs the
existing file before reusing capacity; a later extension completes any additional
space needed. Record damage or an incomplete record *inside* the declared end
fails startup. This is intentionally stricter than legacy torn-EOF recovery.

The boundary is updated in place. A partial boundary write that leaves an invalid
checksum fails closed on restart; there is no fallback that could silently lose
an acknowledged transaction. A checksum-valid boundary with a missing or corrupt
record also fails closed. Successful process-crash tests do not prove atomic
sector writes or power-loss availability. Recovering automatically from torn
boundary metadata would require a separately qualified redundant format.

## Compatibility

Existing `SQWAL001` stores retain append/truncate behavior, with their original
full-snapshot/delta decoding and validation. Opening them does not silently
convert or rewrite the WAL. New and legacy databases may coexist in one manifest.
The manifest and checkpoint formats remain version 1. Old binaries reject
`SQWAL002`; downgrading a new store is unsupported.

`--wal-layout preallocated|append` selects the layout only when initializing a
new store. The default is preallocated. `append` remains available for compatibility
and controlled comparisons; an existing file's version always governs recovery.
An in-place migration command is not part of this slice.

## Qualification and measurements

Balanced six-round comparisons, with 600 ten-row transactions per engine and
full checkpoints every 16 Squeal commits. Pooled medians in milliseconds:

| Background rows | Measurement | Previous WAL | Preallocated WAL | PostgreSQL |
| --- | --- | ---: | ---: | ---: |
| 1,000 | COMMIT | 0.603 | 0.340 | 0.253 |
| 1,000 | Full batch | 1.181 | 0.947 | 0.740 |
| 10,000 | COMMIT | 0.634 | 0.328 | 0.263 |
| 10,000 | Full batch | 1.282 | 0.920 | 0.784 |

At 10k, COMMIT median falls 48% and full-batch median falls 28%, to 1.25x and
1.17x PostgreSQL respectively. Every 10k round improves. The smaller workload
has substantial shared-host noise in its early rounds: despite lower medians,
full-batch means are essentially unchanged (1.917 versus 1.920 ms). Do not infer
a consistent smaller-workload throughput improvement from that pooled median.

The separate fresh-store growth workload has these six-run medians:

| Component | Previous WAL | Preallocated WAL |
| --- | ---: | ---: |
| Startup/initialization | 51.84 ms | 51.83 ms |
| Schema and seed | 2.80 ms | 1.79 ms |
| COPY that forces growth | 19.04 ms | 19.59 ms |
| Subsequent 64 durable writes, with checkpoints | 63.33 ms | 43.99 ms |
| Entire measured lifecycle | 138.97 ms | 119.23 ms |

Total lifecycle median improves 14%, including initialization and growth.
Component medians must not be added together. Startup includes readiness polling;
it is not a standalone allocation timer. PostgreSQL's COPY and subsequent writes
remain faster (8.37 and 16.65 ms). Its startup includes initdb and therefore is
not a fair proxy for ordinary transaction performance.

The candidate grows from 1 MiB to 3 MiB and retains that capacity after resets.
The previous WAL grows during COPY and shrinks after checkpoints. Retaining
capacity costs disk space; growth itself is slightly slower here, and reuse
provides the measured benefit.

A separate normal/profile/PostgreSQL phase run measures ordinary COMMIT at
0.291 ms for normal Squeal versus PostgreSQL's 0.241 ms overall. Squeal checkpoint
COMMIT remains 4.221 ms. Instrumented WAL sync averages 206 microseconds, compared
with 458 microseconds in the earlier slice 017 run; those runs are not paired.
Profiling overhead is visible: instrumented ordinary COMMIT is 0.392 ms, so
instrumented timings are not substituted for normal-build performance.

Qualification passed 207 Rust tests, 22 Python unit checks, 78 legacy and 16 new
storage tests, 1,725 SQL differential statements, all wire/settings/transaction
suites and the unchanged ActiveRecord operations probe. Normal and combined
fault/profile Clippy pass. All benchmark engines recovered acknowledged values
after SIGKILL. Whole upstream regression was not rerun; the score remains 2/235.
No new SQL coverage or Discourse boot qualification is claimed.

[Milestone evidence](../evidence/milestones/019-preallocated-wal.json) records
artifact hashes, commands, round results, lifecycle costs and profiling controls.

The legacy storage suite explicitly creates append-format stores. The new suite
reuses generic acknowledgement, COPY, extended-protocol, crash, sync-error and
directory-poisoning scenarios on preallocated stores, then adds boundary checksum
and semantic bounds, record truncation, stale-tail reuse, growth interruption,
allocation failure, partial boundary failure and mixed-format recovery tests.

`scripts/bench-wal-lifecycle.py` includes fresh initialization, schema/seed work,
a 2 MiB-plus COPY that grows capacity, and 64 subsequent durable commits with
checkpoints. It records each component and total lifecycle time, validates all
values, kills each engine and validates them again after restart. PostgreSQL's
initialization includes initdb, so startup comparisons are not ordinary commit
comparisons. The normal paired benchmark separately measures the existing
1k/10k background-table workload.
