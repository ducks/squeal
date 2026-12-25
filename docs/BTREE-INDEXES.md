# Nonunique btree indexes, in progress

The prior replay stopped at line 32037 on
`CREATE INDEX by_link ON public.topic_link_clicks USING btree (topic_link_id)`.
The next ordinary btree uses boolean and integer columns on directory_columns.

The initial scope is ascending integer and boolean column keys with NULLs
last. Squeal can retain sorted row positions because its native rows are
append-only. Equal keys use the row position as a deterministic tie breaker.
Planner index scans, PostgreSQL page formats, other methods, expressions,
partial indexes and custom ordering are separate work.

## Implementation

Named and generated ordinary indexes share name selection, transaction
reservations, dependency checks, DROP and the 1,024-index catalog limit with
unique indexes. Each ordinary index stores a sorted list of row positions.
INSERT and COPY budget the new entries before evaluating rows and rebuild
the list after a successful batch. This favors simplicity at the current
10,000-row table limit. The executor still scans tables.

Every WAL delta includes the full position list even when the record contains
only appended rows. The first storage run caught 21 failures because shape
validation compared the full list with that partial row set. Recovery now
checks the permutation, validates the relative order of appended rows, then
checks the complete ordering after combining the delta with its predecessor.
The corruption test supplies valid checksums for five invalid lists, including
a permutation that only fails after the old rows are restored.

## Reproduction

Run inside the project Nix shell.

```sh
make lint test test-unique-indexes
make test-storage
python3 tests/storage.py StorageTest.test_ordered_index_delta_corruption
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-btree-indexes/strict-final --timeout 1800
```

## Checkpoint results

Lint, 371 Rust tests and 22 Python tests passed. The live index suite matched
79 statements against PostgreSQL 18.7 and checked prepared CREATE and fragmented
COPY. The SQL differential suite matched 2,074 statements on the build before
the delta recovery fix. The known constant-cast error timing gap remains.

After the fix all 162 storage tests in 21 suites passed, including 50 ordinary
CREATE/DROP fault cases on append and preallocated WAL. The five additional
delta corruptions passed in a separate focused run.

The unchanged release replay created ten indexes, including both ordinary
btree indexes, and exited 3 at line 32086 with 0A000 on
`CREATE INDEX idx_access_control_lists_allowed_group_ids ON public.access_control_lists USING gin (allowed_group_ids)`.
The column is bigint[]. Full restore remains unqualified.
Raw report at `evidence/runs/20261225-btree-indexes/strict-final/report.json`.
