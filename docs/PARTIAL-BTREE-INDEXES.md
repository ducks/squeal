# Partial btree indexes

The prior replay stops on line 32100 at a predicate combining NULL tests,
comparisons, boolean logic and COALESCE. The following indexes also exercise
varchar keys, scalar-array comparisons, and NULL tests on JSONB columns.

The scope is ordinary column indexes with default ascending order and NULLs
last. Only rows where the predicate evaluates to TRUE belong in the index.
Partial unique indexes, expression keys and planner scans remain separate.

## Implementation

Ordinary btree keys support integer and boolean columns, text and varchar
with bytewise ordering, and timestamp columns with or without time zone.
The index stores the predicate SQL, bounded to 8,192 bytes, alongside its
key columns and sorted row positions. CREATE binds even on empty tables.
The supported expressions include boolean combinations, comparisons,
NULL tests, COALESCE, and scalar comparisons with ARRAY constructors.
Direct column NULL tests also work on types such as JSONB. Casts and
arbitrary function calls are outside this subset.

INSERT and COPY evaluate predicates against the staged rows. Only matching
positions consume retained index space. A predicate evaluation failure
discards the entire batch before changing any ordered or GIN index.
The current implementation rebinds predicates per batch and sorts the
combined positions. Queries still scan the table.

During WAL shape validation each position must be distinct and in range.
Only the new rows are available there, so recovery projects the index onto
them and verifies membership. After replay and at checkpoint load it checks
key order and recomputes membership against every row. A missing old row
can only be detected during the full comparison.

## Reproduction

Run inside the project Nix shell.

```sh
make test-unique-indexes lint test
python3 tests/storage.py StorageTest.test_partial_index_corruption StorageTest.test_partial_index_recovery
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-partial-btree-indexes/strict --timeout 1800
```

The release build replayed the unchanged dump through 29 CREATE INDEX
commands. psql exited 3 at line 32219 with SQLSTATE 42601 on the first
DESC in `idx_bpe_browser_backfill`. Its keys are `created_at DESC, id DESC`
and its predicate is `browser IS NULL`. Full restore remains open.
The raw report is in
`evidence/runs/20261225-partial-btree-indexes/strict/report.json`.

## Qualification

Lint, 376 Rust tests, 22 Python tests and 173 storage tests passed. The
storage run includes 50 partial-index fault cases on both WAL layouts and
ten malformed checkpoint and WAL cases. The live suite matched 120 index
statements against PostgreSQL 18.7, plus prepared CREATE and fragmented
COPY checks. The wider suite matched 2,074 differential statements. The known
constant-cast error timing gap remains. The upstream schedule was not rerun.
