# Constraint-backed index drops

Resolving all index names allows DROP INDEX to identify the owning
constraint and table and suggest dropping the constraint instead.
The index and relation use quoted identifiers where needed. The
constraint name is shown as stored. Partition dependency checks
remain separate.

Both WAL layouts matched 41 PostgreSQL 18.7 observations, including
the SQLSTATE, message and hint for primary and unique keys and
duplicate rejection after restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/drop_indexes.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The isolated unit run passed 514 tests with six ignored.
Two unrelated partial integer staging budget assertions failed and
are addressed in slice 896.
