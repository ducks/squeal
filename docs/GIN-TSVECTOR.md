# GIN indexes on tsvector columns

The captured dump contains six ordinary single-column GIN indexes over search
vectors. PostgreSQL 18.7 extracts each canonical lexeme once per vector. The
row retains the weights and positions. The index distinguishes an empty
vector from SQL NULL.

## Scope

A single `tsvector` column with the default GIN operator class is supported.
`CREATE INDEX` builds sorted lexeme and row-position pairs from existing
canonical vectors. INSERT and COPY stage new postings against the shared
catalog budget. Recovery checks every posting against a fresh extraction
from the retained rows. Empty and NULL items keep the original on-disk
placeholder names from integer array GIN indexes. Lexeme keys use a thin
pointer so array postings retain their original size. The index budget
includes the word allocation and UTF-8 bytes in addition to the posting.

Planner scans, tsquery matching, ranking, multicolumn indexes, custom
operator classes, partial GIN indexes and PostgreSQL page formats remain
outside this change. This slice does not qualify a full dump restore or
Discourse search.

## Reproduction

Inside the Nix shell use the pinned PostgreSQL 18.7 build.

```sh
export CARGO_BUILD_JOBS=3
cargo build --bin squeal
python3 tests/gin_tsvector.py
python3 tests/storage.py StorageTest.test_gin_array_corruption StorageTest.test_gin_array_recovery
make lint test test-unique-indexes
```

The live probe compares 16 SQL statements against the reference and covers
fragmented COPY success and failure. Real-process restart tests exercise
append and preallocated WAL at checkpoint intervals 1 and 1000. Ten malformed
checkpoint and delta cases use valid checksums. They cover wrong old and
new lexemes, missing or duplicated entries, and switched empty/NULL rows.

All focused checks passed on this branch, including existing array GIN
corruption and restart coverage. Lint, 377 Rust tests, 22 Python unit tests
and the existing 120 live index comparisons passed. Six Rust tests were
ignored by the standard unit command. The full storage, SQL differential
and upstream regression suites were not rerun for this isolated slice.
