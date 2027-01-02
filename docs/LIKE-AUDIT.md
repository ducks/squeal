# Standalone audit for create_table_like

The pinned PostgreSQL 18.7 script creates its own inheritance parents,
LIKE sources, sequence, composite type, view, indexes, statistics, comments,
transient schema and foreign wrapper, server and tables. The missing LIKE
source is intentional. Catalog reads and psql descriptions use the objects
created in the script and built-in catalogs. No data files, regression
module, helper functions or earlier scheduled tests are needed.

Both fresh-server runs executed all 745 expected output lines. The TAP logs
each show a single passing test without a skip. A byte comparison against
the unchanged expected/create_table_like.out passed on each server.

| Engine | Directory under evidence/runs | Raw matches | Qualified Squeal passes |
| --- | --- | --- | --- |
| PostgreSQL | 1798878974204313430-858814-reference | 1 | 0 |
| Squeal | 1798878983695458531-859331-squeal | 1 | 1 |

These runs establish one-file compatibility in memory. They provide no
durability or full-schedule result. Nineteen harness unit tests and lint passed.

## Reproduction inside nix-shell

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bins
cargo test --bin squeal-regress
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --profile create_table_like --engine reference
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --profile create_table_like --engine squeal --server target/debug/squeal --in-memory
make lint
```
