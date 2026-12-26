# Integer array GIN indexes

The previous replay stopped at line 32086 on a bigint[] GIN index.
PostgreSQL 18.7 ginarrayextract flattens dimensions. ginExtractEntries
deduplicates each row and distinguishes NULL elements, empty arrays and
NULL arrays. The reference accepts generated names and rejects UNIQUE GIN
with 0A000 and a plain integer GIN key with 42704.

The initial scope is a single integer[] or bigint[] column with the default
operator class. Query planning, custom operator classes, text search and
PostgreSQL page formats remain separate.

## Native representation

Each entry pairs an integer or placeholder with a row position. Sorting the
pairs groups all positions for a key together. The extractor removes repeated
keys within a row, including repeated NULL elements. Array dimensions and
lower bounds stay in the source value. The executor still reads table rows.

CREATE builds entries from existing rows. INSERT and COPY stage the new
postings for every index before modifying any of them. They charge retained
pairs against the shared catalog budget. GIN, unique and ordinary btree
indexes share the 1,024-index limit and relation identity lifecycle.

WAL records include the complete postings for each index. Delta validation
checks ordering, bounds and row coverage, then projects the postings onto the
appended rows. Replay reconstructs the combined rows and compares every key
and position against a fresh extraction. Checkpoint recovery performs the
same full comparison. The tests include corruption of a predecessor key that
only the full comparison can detect.

## Reproduction

Run inside the project Nix shell.

```sh
make test-unique-indexes lint test
python3 tests/storage.py StorageTest.test_gin_array_corruption StorageTest.test_gin_array_recovery
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-gin-array-indexes/strict --timeout 1800
```

The unchanged release replay created both access_control_lists indexes.
After twelve indexes, psql exited 3 on line 32100 with SQLSTATE 0A000 at the
WHERE clause of `idx_ai_api_audit_logs_failed_id`. This partial btree index
uses response_status and response_tokens to decide which rows to include.
Full restore remains open. The raw report is at
`evidence/runs/20261225-gin-array-indexes/strict/report.json`.

## Qualification

Lint, 373 Rust tests, 22 Python tests and 168 storage tests passed.
Storage coverage includes 50 GIN publication fault cases across both WAL
layouts and 12 malformed checkpoint and delta cases. The live index suite
matched 101 statements against PostgreSQL 18.7, including 22 new GIN cases,
and exercised prepared CREATE and fragmented COPY. The wider differential
suite matched 2,074 statements. The known constant-cast error timing gap
remains. The unchanged upstream regression schedule was not rerun.
