# Standalone create_type dependency audit

Slice 1354 checked PostgreSQL 18.7's unmodified `create_type.sql`.
The file creates its own shell, base, composite and domain types, functions,
operator, temporary tables and persistent test tables. Its other relations
are built-in catalogs. The file needs the pinned regression module path,
already provided by the core harness. The individual profile now passes
the same path. Squeal uses its native implementations of the supported
module functions.

Fresh runs matched all 469 lines without skips. The standalone PostgreSQL
run selected one file and earned zero Squeal passes. The standalone Squeal
run earned one dependency-qualified pass. Both engines also passed the
two-file replay with `test_setup`. The regression harness passed all 19
unit checks and lint passed.

| Engine | Standalone run under evidence/runs | Setup and create_type run |
| --- | --- | --- |
| PostgreSQL | 1798879059809538054-863190-reference | index-audit-OW4tRR |
| Squeal | 1798879067904455253-863813-squeal | index-audit-HjhwWM |

## Reproduction in nix-shell

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt
cargo build --bins
cargo test --bin squeal-regress
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine reference --profile create_type
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine squeal --server target/debug/squeal --profile create_type --in-memory
bash scripts/index-prerequisites.sh reference test_setup create_type
bash scripts/index-prerequisites.sh target/debug/squeal test_setup create_type
make lint
```

The core schedule establishes the total score separately. These focused
runs do not test binary extension loading, crash recovery or arbitrary
type support callbacks.
