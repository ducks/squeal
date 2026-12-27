# Storage formats and acknowledgement contract

Storage contract established in slice 004 and extended with incremental records
in slices 015 and 019. This is a Squeal format, not PostgreSQL's data directory or WAL.

## Scope

Without --data-dir, Squeal remains volatile. With --data-dir, the server locks
one versioned directory for its lifetime and restores each configured database.
Current writes use [incremental WAL records](INCREMENTAL-WAL.md): complete
metadata plus explicit keep/append/replace row operations. Full catalog snapshots
remain the checkpoint format, and legacy full-snapshot WAL is still readable.
Existing per-database transaction serialization remains in force.
New stores use [preallocated WAL v2](PREALLOCATED-WAL.md); existing v1 WAL
retains its append/truncate behavior. The manifest and checkpoints remain v1.

The root FORMAT manifest contains format_version=1 and database names. New
stores initialize postgres plus explicit --database names. Restart loads all
recorded databases; unknown extra database names are rejected. Database paths
use SHA-256(name), not raw user-controlled names. Unknown formats, old VOLATILE
markers and unrelated nonempty directories are rejected. An advisory exclusive
file lock prevents cooperating Squeal processes from sharing the directory.
Storage entries must belong to the server's OS user and deny group/other access.
Symlinks, unexpected files and missing WAL files are rejected. This assumes a
trusted server user and parent directory, not protection from that user's own
concurrent filesystem modifications.

## Synchronous commit

The session setting `synchronous_commit` defaults to `on`. With no synchronous
standbys, `on` and `local` both require the existing local WAL flush for durable
writes. The on aliases are true, yes and 1. Asynchronous and remote modes return
0A000. Selecting a policy cannot make an in-memory database durable.

The first SET in PostgreSQL 18.7 test_setup now executes. This establishes no
whole-file pass. Run `nix-shell --run 'cargo build --bin squeal && python3 tests/synchronous_commit.py'`
to compare 41 statements, check six rejected values and verify seven committed
rows and the default setting after a forced restart.

## Files and ordering

Each database has a WAL and an optional checkpoint. A file header identifies its
kind/version and database name hash. A record has an eight-byte magic, big-endian
u64 sequence, big-endian u64 payload length, and a SHA-256 over sequence, length
and JSON payload. Payloads have a fixed maximum size. Recovery validates
checksums, sequence continuity, decoded catalog shape and execution limits.
`SQREC001` identifies full catalogs; `SQDEL001` identifies deltas with an exact
predecessor sequence. Checkpoints accept only full catalogs. Old binaries reject
pending delta records; downgrade is not an online-supported operation.

1. Evaluate writes into a private catalog. No uncommitted record is written.
2. Append a complete next-sequence delta WAL record and sync the WAL file.
3. Optionally checkpoint that same catalog: write and sync a temporary checkpoint,
   rename it over the checkpoint, sync the directory, then reset and sync WAL
   to its persistent header. V2 retains initialized capacity and resets its
   checked logical end; v1 truncates. The checkpoint is durable before WAL reset.
4. Publish the catalog in memory, then send successful SQL command completion.

Autocommit writes and explicit transaction commits follow the same ordering.
Read-only statements/transactions do not write WAL. Acknowledged commits must
survive process death assuming successful filesystem sync operations honor their
contract. A lost connection before acknowledgement leaves commit outcome unknown:
a complete record may have become durable even if the client never saw success.

Storage errors never produce successful command completion. Any write/sync error
poisons the whole data directory for the current process; further queries fail
until restart. Disk commits serialize across databases so another database cannot
checkpoint after a shared-storage failure. Sync calls currently block runtime
workers; this first version does not establish responsive concurrent disk I/O.
A failed commit can nevertheless appear during recovery if its record reached
disk before the error. This uncertainty is reported explicitly. No attempt is
made to roll back a possibly durable commit by silently truncating its record.

## Recovery and corruption

Start from a validated checkpoint and replay later valid WAL records. Older WAL
records may remain after a crash during checkpointing; validate and skip them.
In v1, an incomplete final WAL header or payload is reported as a torn, unacknowledged
suffix, truncated back to the last complete boundary and synced before service.
Complete records with bad checksums, invalid sequence/length, invalid catalog
contents, or damaged checkpoints cause startup to fail. Do not guess past damage.
This tail policy assumes the sync contract; arbitrary external truncation of an
acknowledged log is not equivalent to a process crash and cannot always be detected.
V2 instead requires complete validated records through its checksummed logical
end. Damaged boundary metadata or torn records within that interval fail closed;
bytes outside it are unused capacity, not inferred records.

Stale checkpoint temporary files are ignored; the installed checkpoint is the
only recovery source. Interrupted first-time initialization is rejected if its
manifest was never installed. No user data could have been acknowledged before
that manifest was synced and the listener started.

## Validation and limits

Use a separate fault-injection build to pause at WAL write, WAL sync, publication,
checkpoint sync/rename/directory-sync and WAL-truncation boundaries. A test
controller kills the actual server, then opens the same directory with a normal
server and checks recovered rows/schema. Also kill after a client received success.
Inject partial writes followed by WriteZero/ENOSPC, and sync failures, against
real temporary files. Verify error responses and poisoned-state behavior; these
are injected I/O failures, not tests that fill the user's filesystem.

Test corrupt/truncated records and checkpoints, unknown formats and simultaneous
startup. Keep the unchanged boolean regression and transaction tests passing.
Process SIGKILL tests do not simulate power loss, controller caches, filesystem
bugs or hardware failure. No claim is made beyond the tested acknowledgement and
filesystem-sync assumptions. Backups, replication, online upgrades and production
readiness remain out of scope.

The original storage slice passed 14 integration tests, including nine crash boundaries,
three injected I/O failures, recovery after acknowledged writes, multi-database
failure containment, ownership/permissions, dangling symlinks and relative paths.
The normal binary ignores fault-injection environment variables; fault behavior
requires a separate Cargo feature and binary in target/faults.
The incremental-WAL slice expanded the legacy storage suite to 78 tests,
including delta replay, valid-checksum malformed deltas, mixed legacy records,
covered checkpoint records and missing/duplicated/reordered predecessors.
The preallocated-WAL slice adds 16 real-process tests for the new format and
repeats the legacy suite, for 94 storage tests total. See its qualification report.

The original storage slice recorded a release-build, 128-insert measurement in
evidence/milestones/004-storage-smoke.json. It counts snapshot WAL/checkpoint bytes
against inserted value text bytes, not physical device writes. It also kills and
restarts the server to verify every acknowledged row. This tiny single-client
workload is a write-cost baseline, not a general database performance claim.
The initial measurement wrote 566,817 format bytes for 4,370 bytes of inserted
value text, about 130x amplification. Median commit roundtrip was 1.53 ms and p95
4.27 ms on this unpinned local host. Snapshot cost grows with the entire catalog;
these timings do not predict larger databases or concurrent-client performance.

`make bench-storage` measures logical record growth with checkpoints disabled for
its short workload, verifies recovered values, and writes a unique raw report
under `evidence/runs`. It does not infer delta size from checkpoint size or
overwrite the historical snapshot baseline. `--binary` and `--seed-rows` allow
the same workload to compare retained binaries and an unchanged background table.
It separately reports physical file capacity. Record-byte totals exclude v2
boundary updates, initialization, checkpoint and physical device writes.
