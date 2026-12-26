# Discourse index replay

On 2026-12-26 the merged engine at `4c7db7a` created **all 904**
explicit indexes in the unchanged dump. The last was `web_hooks_tags`
on line 38337.

| Index kind | Created | Dump total | Remaining |
| --- | ---: | ---: | ---: |
| Ordinary btree | 553 | 553 | 0 |
| Unique btree | 339 | 339 | 0 |
| GIN | 10 | 10 | 0 |
| BRIN | 2 | 2 | 0 |
| Total | 904 | 904 | 0 |

The dump also defines 379 primary keys before the explicit indexes.
Including their backing indexes brings the count to 1,283 of 1,283.
This inventory covers application DDL in the dump and excludes system
catalog and extension internals.

## First error at 011b110

On line 38344, psql stopped with SQLSTATE 42601 at
`CREATE TRIGGER category_settings_require_reply_approval_readonly`.
This is the first of five [trigger attachments](TRIGGER-ATTACHMENT-CONTRACT.md).
The psql exit was 3 without a timeout. The [next replay](TRIGGER-ATTACHMENTS.md)
passed all five declarations and stopped on a foreign key.

## Reproduce

Run in the project Nix shell. For this pg_dump file, each explicit index
occupies one line. The statement count agrees with its INDEX headers.

```sh
dump=evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql
grep -Ec '^CREATE (UNIQUE )?INDEX ' "$dump"
grep -c '^-- Name: .*; Type: INDEX;' "$dump"
grep -c '^    ADD CONSTRAINT .* PRIMARY KEY ' "$dump"
make lint test test-unique-indexes test-brin
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-index-replay-011b110/strict --timeout 1800
```

The [milestone record](../evidence/milestones/011b110-index-replay.json)
includes the exact dump and release binary hashes.

## Combined checks

Lint, 400 Rust tests, 22 Python tests and 202 storage tests across 21
suites passed. Six Rust tests were ignored. The live index suites matched
513 statement comparisons across index and expression suites, plus
persisted key ordering and corruption checks. The SQL suite matched
2,074 statements. Known constant-cast and varchar assignment error phases
and folded COALESCE metadata still differ. The upstream regression
schedule was not rerun.
