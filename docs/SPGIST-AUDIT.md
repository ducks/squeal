# SP-GiST regression prerequisites

Slice 1155 checks PostgreSQL 18.7's unchanged `create_index_spgist`.
It derives point rows from `tenk1` and text keys from `road`. Both
relations come from `test_setup`. The regression builds its own quad,
k-d and radix indexes and uses no objects from `create_index`.

## Fresh runs in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
cargo test --bin squeal-regress
bash scripts/index-prerequisites.sh reference test_setup create_index_spgist
bash scripts/index-prerequisites.sh target/debug/squeal test_setup create_index_spgist
make lint
```

PostgreSQL reference run `index-audit-Qc2EYL` passed 2/2. Squeal run
`index-audit-GtNH22` passed 2/2 independently. Neither skipped a file.
The SP-GiST output matched all 1,377 lines. Harness tests verify that
a matching result with missing setup cannot qualify. Lint passed.

Only a full core run establishes the score. These checks do not address
the on-disk layout or concurrency guarantees of PostgreSQL's indexes.
