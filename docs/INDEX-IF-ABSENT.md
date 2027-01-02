# Conditional named indexes

CREATE INDEX IF NOT EXISTS requires an explicit name. The server resolves
the table, columns and operator class before checking for a duplicate name.
An existing relation yields a notice and retains its identity. A missing
name follows the ordinary index build path. A collision is not an assertion
that the existing definition or relation kind matches the requested one.
The existing index expression, partition and concurrency limits still apply.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_if_absent.py
python3 tests/conditional_drop.py
make lint
```

Lint passed. Each WAL layout matched 32 conditional index checks and 49
conditional drop checks. The unchanged create_index file still has gaps
in comments, predicates, index methods and plans.
