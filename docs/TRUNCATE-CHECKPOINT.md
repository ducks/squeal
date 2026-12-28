# Truncate and checkpoint

`TRUNCATE [TABLE] relation [, ...] [CONTINUE IDENTITY] [RESTRICT]` includes
inheritance descendants. An incoming foreign key from outside the target
set blocks the command even if the referencing table is empty. The engine
clears row buffers, resets the row estimate and rebuilds indexes on a staged
catalog. Table identities, definitions and sequence state survive. The
session can also truncate its temporary tables.

`CHECKPOINT` snapshots the current database's committed catalog, including
when an explicit transaction has staged writes. A new store first appends
a baseline record to establish a positive sequence. The same storage lock,
sync ordering, WAL reset and failure fencing apply to manual and automatic
checkpoints. Memory databases have no durable buffers to flush.

## Evidence

Run from the repository root in the pinned shell.

```sh
make lint test
cargo build --bin squeal && python3 tests/truncate_checkpoint.py
```

The differential compares 37 statements per WAL layout with PostgreSQL
18.7, including an indexed enum, temporary tables, inherited rows, failed
multi-table statements, foreign keys and rollback. It checks the WAL file
length or logical end and kills the server before reopening the directory.
Recovery retains the committed rows present before the last uncommitted
truncate. The unchanged upstream hash_index script executed both TRUNCATE
and all three CHECKPOINT commands in a standalone diagnostic run.

## Limits

This slice excludes ONLY, CASCADE, RESTART IDENTITY, mixed temporary and
permanent table sets, truncate triggers, cluster-wide checkpoints and
checkpoint options. Squeal's storage model has no PostgreSQL hash overflow
pages. The standalone hash_index run still had unrelated differences,
including file access, hash operator classes and cursor syntax.
