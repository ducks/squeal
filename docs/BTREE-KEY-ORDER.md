# Btree key order

The previous replay stopped at line 32219 on a partial index over
`created_at DESC, id DESC`. PostgreSQL 18.7 indexcmds.c sets NULLs first
by default for descending keys and last for ascending keys. Explicit
NULLS FIRST and NULLS LAST override the default independently for each key.

## Behavior

Ordinary btree indexes support per-column ASC, DESC, NULLS FIRST and
NULLS LAST, including partial indexes. Equal keys use ascending row position
as the final tie breaker. These settings do not change SELECT planning or
the separate ORDER BY grammar. Explicit ordering on GIN or unique indexes
is rejected. INCLUDE columns remain separate work.

Default-order indexes omit the order field, as before. Fixed-size column,
predicate and order data use boxed slices or strings so the in-memory charge
for a legacy definition stays unchanged. Recovery checks the option count,
then verifies row membership and order using the same comparison as writes.

The storage test builds 16 two-column partial indexes through prepared DDL,
adds rows by INSERT and fragmented COPY, and reads the native checkpoint.
For each index it compares the retained positions with PostgreSQL 18.7
ORDER BY results, using insertion position to break ties. The comparison
includes duplicate keys, NULL keys and excluded rows.

## Reproduction

Run inside the project Nix shell.

```sh
make lint test test-unique-indexes
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-btree-key-order/strict-final --timeout 1800
```

The unchanged release replay created 30 indexes. psql exited 3 with
SQLSTATE 0A000 on line 32226 at the INCLUDE clause of
`idx_bpe_crawler_created_at_covering`. The index has one timestamp key
and three included columns. Full restore remains open. The raw report
is in `evidence/runs/20261225-btree-key-order/strict-final/report.json`.

## Qualification

Lint, 378 Rust tests, 22 Python tests and 179 storage tests passed. Storage
checks include all 16 ordering combinations, eight malformed WAL and
checkpoint cases, and 50 CREATE/DROP publication fault cases across both
WAL layouts. The live index suite matched 136 statements. The wider SQL
suite matched 2,074 statements. The known constant-cast error timing gap
remains. The full upstream regression schedule was not rerun.
