# Standalone tuplesort audit

Slice 1017 verified the unchanged PostgreSQL 18.7 tuplesort.sql against
fresh instances. The script creates its own temporary UUID and integer
tables, fills them from generated series and literals, and creates the
indexes used in the plans and CLUSTER checks. It has no external fixtures,
prior user-defined routines, conditional skips or required earlier DDL.

Both TAP logs show a single passing test with no skips. Each output has
705 lines including both aggregate queries, the duplicate-sensitive
CLUSTER orders and the final merge plans.

| Engine | Run directory under evidence/runs | Raw matches | Qualified Squeal passes |
| --- | --- | --- | --- |
| PostgreSQL | 1798859954441354298-4066880-reference | 1 | 0 |
| Squeal | 1798859970390594029-4068146-squeal | 1 | 1 |

All 14 harness unit tests and make lint passed. This verifies one regression file
in memory. Matching the low work_mem output does not establish disk
spill, abbreviated-key optimization, restart or full-schedule behavior.

## Reproduction in nix-shell

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt
cargo build --bins
cargo test --bin squeal-regress
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine reference --profile tuplesort
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine squeal --server target/debug/squeal --profile tuplesort --in-memory
make lint
```
