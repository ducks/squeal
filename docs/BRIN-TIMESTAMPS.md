# Timestamp BRIN indexes

Slice 011b100 supports one timestamp or timestamptz column using the
default BRIN minmax operator class. Both browser pageview indexes in
the captured dump use this form.

Squeal stores rows consecutively without PostgreSQL heap pages. Each
native range covers 128 consecutive row positions. Its summary contains
the smallest and largest non-NULL timestamp in microseconds and a flag
for NULL presence. An all-NULL range has no bounds. An empty table
has no ranges. The range width is part of this native storage layout.

CREATE summarizes existing rows. INSERT and COPY stage updates to the
last range and charge each new range against the shared index budget.
The staged definitions are published after the other indexes accept
the batch. Recovery checks the full range count in delta metadata and
recomputes each summary after combining appended and predecessor rows.
Existing stores with no BRIN definitions still load.

Partial and multicolumn BRIN indexes, operator class overrides, storage
parameters, INCLUDE columns, planner scans and maintenance commands
remain outside this slice. The implementation makes no PostgreSQL page
format or scan performance claim.

## Reproduce

Run in the project Nix shell.

```sh
make test-brin lint test test-unique-indexes
make test-storage
make test-sql
cargo build --bin squeal --features fault-injection --target-dir target/faults && python3 tests/storage.py StorageTest.test_brin_recovery StorageTest.test_brin_corruption StorageTest.test_brin_publication_faults && python3 tests/preallocated_storage.py PreallocatedTest.test_brin_recovery PreallocatedTest.test_brin_publication_faults
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-brin-timestamps/final --timeout 1800
```

The first COPY comparison exposed a timestamp input classification
difference. Unrecognized bare alphabetic words now raise 22007.
Relative date keywords remain explicitly unsupported. The original
one-byte COPY probe checks that a bad second row aborts the entire
batch. Additional direct casts exercise the same error classification.

## Qualification

Lint, 388 Rust tests and 22 Python tests passed. Six Rust tests were
ignored. The live checks matched 30 BRIN statements, 243 other index
statements and 32 ordering comparisons. Prepared creation, index identity,
rollback and fragmented COPY were also checked.
The SQL suite matched 2,074 differential statements. Existing error phase
and COALESCE result metadata differences remain.

All 198 storage tests across 21 suites passed. After the timestamp
error fix the five focused storage tests passed again, covering 16
checksummed corruption cases and 50 CREATE and DROP fault scenarios.
Four restart configurations check the exact bounds and NULL flags on
both sides of the first 128-row boundary.

Strict replay created 310 indexes. Both pageview BRIN definitions
succeeded. At line 34186 the parser returned 42601 on the expression
`md5((url)::text)` in a composite unique index. The psql exit code was
3 with no timeout. Full restore remains open. The upstream regression
schedule was not rerun.
