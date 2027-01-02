# Index property regression prerequisites

Slice 1156 checks the seven index references in PostgreSQL 18.7's
unchanged `amutils`. The regression also builds two indexes on a
temporary table of its own.

| Producer | Index |
| --- | --- |
| geometry | gcircleind |
| create_index | onek_hundred, botharrayidx |
| create_index_spgist | sp_radix_ind, sp_quad_ind |
| hash_index | hash_i4_index |
| brin | brinidx |

The replay includes `test_setup` and the six geometry table producers.
`POINT_TBL` comes from setup. The separate `point` file tries invalid
inserts and queries that table. The harness still requires the full
existing prerequisite audit of each producer, including `geometry`.

## Fresh runs in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
cargo test --bin squeal-regress
bash scripts/index-prerequisites.sh reference test_setup lseg line box path polygon circle geometry create_index create_index_spgist hash_index brin amutils
bash scripts/index-prerequisites.sh target/debug/squeal test_setup lseg line box path polygon circle geometry create_index create_index_spgist hash_index brin amutils
make lint
```

PostgreSQL reference run `index-audit-DFVlCp` passed 13/13. Squeal run
`index-audit-Teub0B` independently passed 13/13. Neither skipped a file.
All 254 lines of `amutils` matched. Harness tests covered removing each
producer in turn, and lint passed. The full core run determines the score.
Property checks do not establish performance or storage equivalence.
