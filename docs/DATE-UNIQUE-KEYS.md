# Daily uniqueness on timestamp columns

The board and card history indexes in the dump enforce one qualifying
row per day for a composite key. Slice 011b102 supports parenthesized
`(created_at::date)` keys on timestamp without time zone. Generated names
use the source column. Each key position can have one expression.
The conversion uses the same signed day arithmetic as SQL casts, including
dates before 2000 and both infinities. The stored timestamp remains intact.

The conversion from timestamptz to date depends on the session time zone.
Index creation rejects it with 42P17. Computed cast inputs and ordinary
date expression keys are outside this slice.

## Reproduce

Run in the project Nix shell.

```sh
cargo build --bin squeal && python3 tests/date_unique.py
make lint test
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-date-unique-keys/strict --timeout 1800
```

The live test checks 39 SQL statements and two fragmented COPY operations
against PostgreSQL 18.7. It repeats them with restart on each combination
of append or preallocated WAL and checkpoint interval 1 or 1000. Coverage
includes leap days, midnight boundaries on both sides of the PostgreSQL
epoch, duplicate builds, filtered batches, NULL policies and rollback.

Lint, 390 Rust tests and 22 Python unit tests passed. The unchanged dump
created 396 of 904 explicit indexes and stopped at the ordinary lower
expression on line 34788 with 42601. The psql exit was 3 without timeout.
The upstream regression schedule was not rerun.
