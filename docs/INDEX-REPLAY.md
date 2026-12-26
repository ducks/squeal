# Discourse index replay

On 2026-12-26 the merged engine at `db3aa9e` created **537 of 904**
explicit indexes in the unchanged dump. The remaining 367 include
the first failing statement. Replay stops on the first error, so this
count includes later statements that may already work individually.

| Index kind | Created | Dump total | Remaining |
| --- | ---: | ---: | ---: |
| Ordinary btree | 317 | 553 | 236 |
| Unique btree | 208 | 339 | 131 |
| GIN | 10 | 10 | 0 |
| BRIN | 2 | 2 | 0 |
| Total | 537 | 904 | 367 |

The dump also defines 379 primary keys before the explicit indexes.
Including their backing indexes brings the count to 916 of 1,283.
This inventory covers application DDL in the dump and excludes system
catalog and extension internals.

## First error

On line 35775, `index_notifications_on_data_display_username` extracts
`display_username` from the JSONB cast of `notifications.data` with
`->>`. It repeats the expression in a partial predicate to exclude NULLs.
The parser returned 42601 at the expression key. The psql exit was 3
without a timeout. Full restore and upstream regression credit remain open.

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
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-index-replay-011b103/strict --timeout 1800
```

The [milestone record](../evidence/milestones/011b103-index-replay.json)
includes the exact dump and release binary hashes.

## Combined checks

Lint, 392 Rust tests, 22 Python tests and 202 storage tests across 21
suites passed. Six Rust tests were ignored. The live index suites matched
342 statements and 40 persisted order comparisons. The SQL suite matched
2,074 statements. Known constant-cast and varchar assignment error phases
and folded COALESCE metadata still differ. The upstream regression
schedule was not rerun.
