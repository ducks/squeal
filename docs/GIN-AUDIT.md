# Standalone GIN audit

Slice 816 reviewed the pinned PostgreSQL 18.7 gin.sql and gin.out.
The script creates gin_test_tbl, the temporary and unlogged versions
of t_gin_test_tbl, their GIN indexes, and all three helper functions.
It uses built-in types, operators, settings and generate_series and
requires no data files or earlier DDL. It has no conditional skips.

The individual harness profile ran the unchanged test on separate
fresh servers. Both TAP logs report one test passed and neither reports
a skip. Both outputs contain the ten-row comparison of actual bitmap
hits, heap rechecks and aggregate results.

| Engine | Run directory under evidence/runs | Raw matches | Qualified Squeal passes |
| --- | --- | --- | --- |
| PostgreSQL | 1798851684903755368-3317836-reference | 1 | 0 |
| Squeal | 1798851701427468953-3319077-squeal | 1 | 1 |

These runs exercise one file of 235. The Squeal run used an in-memory
database. It provides no crash-recovery or full-schedule evidence.
All eleven harness unit tests and make lint passed.

## Reproduction in nix-shell

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt
cargo build --bins
cargo test --bin squeal-regress
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine reference --profile gin
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine squeal --server target/debug/squeal --profile gin --in-memory
make lint
```
