# Temporary partition lifetime

Temporary partition parents and leaves accept commit actions after
their partition clauses. Each leaf controls its own row cleanup. A
parent dropped at commit also removes its partitions and inheritance
descendants. A preserved leaf keeps rows when its storage-free parent
uses DELETE ROWS.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_partitions.py
python3 tests/temp_foreign_keys.py
make lint
bash scripts/index-prerequisites.sh target/debug/squeal test_setup temp
```

PostgreSQL 18.7 matched 76 partition and 50 foreign-key observations
per WAL layout. The unchanged replay passed test_setup and matched the
partition and inheritance sections. Other differences in temp include
temporary routines, search paths, prepared transactions and buffer pins.
Lint passed.
