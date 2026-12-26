# Btree INCLUDE columns

The previous replay stopped at line 32226. Four indexes in the capture use
INCLUDE, all ordinary btrees. Three also have a WHERE predicate. The first
stores topic_id, user_id and ip_address for rows with score above 55.

PostgreSQL 18.7 permits repeated included columns and key columns repeated
as payload. Generated names incorporate both lists. The 32-column limit
counts both lists. Included values do not determine key order.

## Implementation

Ordinary btree indexes accept a column list after INCLUDE and an optional
WHERE predicate. Key order specifications apply only to the leading key
columns. Non-key values can use stored types without a btree operator class,
including JSON. Ordinary btree keys now also accept inet. Recovery validates
network prefixes before invoking the network comparator.

The index stores a typed payload for each sorted position. CREATE builds
the payloads from existing rows. INSERT and COPY charge the additional
matching payloads against the shared catalog budget before publication.
After sorting, the implementation rebuilds the payloads in position order.
The bounded engine still scans tables for SELECT. Unique INCLUDE, GIN
INCLUDE, expressions in INCLUDE and index-only query plans remain open.

WAL shape validation checks entry counts and payload widths before projecting
the positions and payloads onto new rows together. Full replay and checkpoint
validation compare each included value with its referenced row using the
same representation comparison as the WAL encoder. This preserves distinctions
such as signed zero and numeric scale. Legacy indexes omit the include field
and retain their earlier memory charge.

## Reproduction

Run inside the project Nix shell.

```sh
make test-unique-indexes lint test
make test-storage
python3 tests/storage.py StorageTest.test_include_inet_order_against_postgres
make test-sql
python3 tests/gin_tsvector.py
python3 tests/trigger_attachment_reference.py
python3 tests/foreign_key_reference.py --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-btree-include/strict --timeout 1800
```

The release build created 59 indexes, including the first three covering
indexes. The unchanged dump stopped on line 32429 with SQLSTATE 0A000 at
the WHERE clause of `idx_dwf_call_runs_on_child_execution_id`. It is a
unique index on child_execution_id restricted to non-NULL values. psql
exited 3 without a timeout. Full restore remains open. The raw report is
in `evidence/runs/20261225-btree-include/strict/report.json`.

## Qualification

Lint, 382 Rust tests, 22 Python tests and 184 storage tests passed. Storage
coverage includes 14 malformed checkpoint and delta cases and 50 publication
fault scenarios across both WAL layouts. A separate check compared stored
inet order and payloads against PostgreSQL after fragmented COPY.
The live index suite matched 159 statements and the broader SQL suite
matched 2,074. The constant-cast error timing difference remains.

The merged tsvector GIN tests passed. The trigger and foreign key probes
passed 81 and 62 reference checks respectively, with zero native credit.
The upstream regression schedule was not rerun.
