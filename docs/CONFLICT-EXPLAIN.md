# Column conflict plans

EXPLAIN (COSTS OFF) for INSERT VALUES with ON CONFLICT DO NOTHING
uses the write path's column matching and reports all matching unique
indexes. Planning does not insert rows. Coverage includes reordered
and repeated columns, composite indexes, primary keys, no target and
the unmatched target error. Update actions, expression targets, source
queries and RETURNING remain unsupported for these plans.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/conflict_explain.py && python3 tests/conflict_batch.py && python3 tests/conflict_alias.py && make lint
```

13 plan observations, 35 batch checks and 28 alias checks matched PostgreSQL.
Lint passed.
