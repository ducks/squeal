# WAL sync and file growth

The next useful storage experiment is initialized WAL space with a separately
tracked logical end. Merely replacing `sync_all()` with `sync_data()` does not
remove file growth. This slice measures that distinction before introducing a
new durable format.

## Method and guarantees

`scripts/bench-wal-sync.py` runs six rotated orders of six cases on the same
filesystem as the engine data: append, KEEP_SIZE allocation, and overwriting
zero-filled/synced space, each with fsync or fdatasync. Each case performs 200
writes per round. Reports retain every write/sync duration and setup time, then
check final size and exact contents. Setup is outside the per-write timing.
Results are a syscall diagnostic, not a database benchmark or crash test.

KEEP_SIZE reserves extents but still grows logical EOF as writes proceed.
Initialized files avoid that growth inside the prepared region, at the cost of
upfront initialization. The local filesystem is ext4. Runs use a shared host,
without pinned CPUs, cold-cache control or power-loss simulation.

Linux fdatasync still flushes metadata required to retrieve data, including a
changed file size. It can omit timestamps and unrelated metadata; it does not
replace directory sync. See the [Linux sync contract](https://www.man7.org/linux/man-pages/man2/fdatasync.2.html)
and [Rust File synchronization methods](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data).

The pinned PostgreSQL 18.7 `src/backend/access/transam/xlog.c`, around lines
3240-3260, zero-fills new segments and explains why syncing that allocation makes
later fdatasync/O_DSYNC sufficient. Around line 8773 it selects pg_fdatasync for
that configured WAL sync method. This is a reference for design, not a claim
that Squeal's WAL or durability format matches PostgreSQL.

The engine experiment changes only the ordinary WAL append sync to sync_data.
Creation, recovery truncation, checkpoint sync, directory sync and checkpoint
WAL truncation retain sync_all. The existing binary is preserved and compared
with the candidate and PostgreSQL in six balanced rounds at each catalog size.
Each round writes 100 transactions of ten rows. All engines validate values and
recover their acknowledged final tables after SIGKILL. Full checkpoints remain
every 16 Squeal commits. These engine samples pool ordinary/checkpoint commits;
they are not the classified phase measurements from slice 017.

## Results

Filesystem write-plus-sync medians in milliseconds, 1,200 samples per cell:

| File layout / sync | 1 KiB writes | 8 KiB writes |
| --- | ---: | ---: |
| Growing / fsync | 0.432 | 0.480 |
| Growing / fdatasync | 0.435 | 0.473 |
| KEEP_SIZE allocation / fsync | 0.422 | 0.439 |
| KEEP_SIZE allocation / fdatasync | 0.424 | 0.440 |
| Initialized / fsync | 0.193 | 0.203 |
| Initialized / fdatasync | 0.179 | 0.189 |

Initialized fdatasync writes are about 2.4x to 2.5x faster than growing/fsync
writes here. KEEP_SIZE allocation gives only a small improvement. One exploratory
8 KiB run overlapped compilation and is excluded; both reported runs followed
the completed build and ran sequentially. All final file sizes/contents matched.

Real engine pooled COMMIT medians, 600 transactions per engine at each size:

| Background rows | Original sync_all | Candidate sync_data | PostgreSQL |
| --- | ---: | ---: | ---: |
| 1,000 | 0.563 ms | 0.563 ms | 0.239 ms |
| 10,000 | 0.546 ms | 0.535 ms | 0.231 ms |

The candidate does not consistently improve performance. At 10k, full-batch
medians are 1.015/1.016 ms for original/candidate, and mean COMMIT actually rises
from 0.842 to 0.871 ms. At 1k, full-batch medians are 1.063/1.086 ms and mean
COMMIT rises from 1.245 to 1.391 ms. Outliers and checkpoint costs make means
substantially higher than medians. Per-round commit ratios are mixed; the
small pooled median difference does not justify retaining this change.

**The sync_data candidate was removed. No engine behavior changes in this slice.**
The raw candidate patch and both binaries are retained with hashes. Lint, 207
Rust and 22 Python tests pass on the final tree; 78 ARF specs validate. All three
engine variants recovered their acknowledged final tables at both sizes. The
storage fault suite, SQL differentials, ActiveRecord and whole upstream schedule
were not rerun because the candidate was rejected and storage source restored.
This does not qualify initialized-space recovery for Squeal.

[Milestone evidence](../evidence/milestones/018-wal-sync-investigation.json)
contains commands, raw artifact hashes, distributions and the rejected patch hash.

```sh
nix-shell --run 'python3 scripts/bench-wal-sync.py --bytes 1024 --output evidence/runs/my-sync-1024.json'
nix-shell --run 'python3 scripts/bench-wal-sync.py --bytes 8192 --output evidence/runs/my-sync-8192.json'
```

## Follow-up format work

The current writer seeks to physical EOF and recovery reads framed records to
EOF. Simply adding zero padding would violate that contract. Keeping a large
file across checkpoints also introduces stale-record risks. A separate slice
must define:

- Versioned segment headers and generation/sequence identity, with explicit
  bounds and migration from the existing format.
- A recoverable logical end, with validated framing that distinguishes unused
  space from torn records and corruption. Never treat arbitrary invalid records
  as harmless padding.
- Sync-before-acknowledgement for records, and durable initialization/directory
  installation before a segment can be referenced.
- Checkpoint/recycling ordering that cannot replay stale records after a crash.
- Allocation failure, segment rollover, truncation, corrupted end metadata,
  mixed old/new stores and crash-boundary tests.

Initialization and rollover costs must remain in end-to-end benchmarks; moving
them outside individual commit timing does not make the cost disappear. Group
commit and asynchronous checkpointing are separate concurrency/policy work.
