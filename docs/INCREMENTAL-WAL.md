# Incremental WAL contract

Slice 015 retains the storage container manifest and file headers at version 1.
Legacy `SQREC001` records contain full catalogs. New `SQDEL001` records use the
same bounded frame (sequence, length, SHA-256 of those fields and payload), with
a distinct, strictly decoded JSON delta payload. Old binaries fail closed on a
pending delta record. This is not PostgreSQL WAL compatibility.

Each delta contains `base_sequence`, exactly one less than its record sequence;
`catalog`, the complete next schema, relation allocator and sequence metadata
with all table row arrays empty; and `rows`, exactly one operation per next table:

- `Keep { expected_rows }` reuses a previous table's rows.
- `Append { expected_rows, values }` reuses those rows then appends new rows.
- `Replace { values }` supplies all rows of a new or replaced table.

Keep/Append require the same allocated relation OID and exact prior row count.
Absent tables are dropped. Metadata is a complete replacement, preserving
sequence reservations, ownership, defaults and allocator high-water marks.
Unknown fields, extra/missing row operations, nonempty metadata rows and invalid
counts/types/budgets are errors. Replay validates the complete resulting catalog.
The existing 128 MiB full-snapshot encoded-size bound also applies before a
commit is logged and after replay. Exact row-array encoded lengths are cached
with immutable rows and invalidated on append; unchanged rows are not serialized
again to enforce this bound. This prevents accepting a catalog that cannot later
be checkpointed, even when JSON escaping expands a valid logical payload.

The writer compares against the currently committed catalog under the existing
exclusive transaction lock. Shared row identity avoids examining untouched data.
For changed row collections, append detection compares stored representations,
including float bits and JSONB display scale, rather than SQL equality. A changed
prefix falls back to Replace. No fixture-specific or SQL-text dispatch is used.

Checkpoints remain full `SQREC001` catalogs. A synced WAL delta precedes a synced
checkpoint, atomic rename and directory sync; only then may WAL be truncated and
synced. Publication and acknowledgement remain last. Any storage failure poisons
the directory. The predecessor catalog is never advanced on a failed commit.

Recovery starts from the checkpoint and applies only newer deltas with an exact
predecessor sequence. Obsolete records left by an interrupted checkpoint still
undergo framing, checksum and standalone payload validation. Their operations
cannot be applied against a later checkpoint, so predecessor row identity/count
checks apply only to replayed deltas. Torn final suffix handling is unchanged.

Full catalog validation and periodic full checkpoints remain costs. Changed-table
prefix comparison and encoded-length calculation are linear, metadata is still
logged each commit, and no new concurrency, power-loss or production-readiness
guarantee is implied.

The subsequent [commit performance pass](COMMIT-VALIDATION-PERFORMANCE.md) reuses
validation of unchanged rows and exact encoded prefix sizes, preserving the
invariants above while reducing repeated scans.

## Qualification and measurements

Passed 1,725 SQL differential statements, 202 Rust tests, 19 Python tests,
78 storage/fault tests and all wire, transaction, settings and real ActiveRecord
checks. New tests cover row deltas, drop/recreate, sequence metadata, mixed legacy
snapshots, malformed checksummed deltas, covered checkpoint records, missing or
reordered predecessors, exact stored representations and checkpoint-size bounds.
Migration publication retains the actual recovered predecessor until its delta
is durable. Whole upstream remains 2/235, not rerun for this slice.

The WAL-only smoke inserts 128 individual rows beside an unchanged 10,000-row
table, with checkpoints disabled for the short run. Exact WAL growth fell from
81,093,763 bytes to 119,488 bytes: 99.85% less, or 679x smaller. Both runs recovered
every inserted and unchanged value after SIGKILL. This excludes setup, checkpoint
bytes and physical filesystem/device amplification. The separate smoke runs'
latencies are not comparative acceptance evidence.

The durable latency comparison keeps full checkpoints enabled every 16 commits.
It runs old Squeal, new Squeal and pinned PostgreSQL 18.7 through all six engine
order permutations. Each round inserts 100 batches of ten rows, with an unchanged
background table of the size below. Pooled nearest-rank p50 milliseconds:

| Unchanged rows | Measurement | Before | After | PostgreSQL | Before / after |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | Full durable batch | 1.414 | 1.073 | 0.661 | 1.32x |
| 1,000 | COMMIT | 0.912 | 0.590 | 0.237 | 1.54x |
| 10,000 | Full durable batch | 4.735 | 1.566 | 0.693 | 3.02x |
| 10,000 | COMMIT | 3.974 | 0.992 | 0.253 | 4.01x |

Full-batch and COMMIT medians improved in every round at both sizes. The host
is shared and unpinned: 10,000-row full-batch round ratios ranged from 1.94x to
14.51x, so the pooled figure is a workload observation, not a guaranteed speedup.
No read improvement is claimed. All three engines recovered acknowledged data
after SIGKILL. PostgreSQL fsync, synchronous_commit and full_page_writes stayed on.

Raw measurements, binary/source hashes, per-round ratios and commands are in
[milestone evidence](../evidence/milestones/015-incremental-wal.json).

```sh
nix-shell --run 'cargo build --release --bin squeal'
nix-shell --run 'python3 scripts/bench-storage.py --seed-rows 10000'
nix-shell --run 'python3 scripts/bench-compare.py --rows 10000 --rounds 6 --write-transactions 100 --baseline-binary /path/to/squeal-before'
```
