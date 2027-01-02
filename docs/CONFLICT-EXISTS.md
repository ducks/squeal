# Conflict predicates with correlated EXISTS

Bind a single equality probe from a conflict UPDATE predicate. Validate all
inner SELECT targets, then evaluate only the correlation column to build the
membership set. Null probes find no match. Complex plans, partition routing
and batches remain unsupported for this path. EXPLAIN is a separate step.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_exists.py && python3 tests/conflict_explain.py && python3 tests/conflict_batch.py && make lint
```

Seventeen EXISTS observations, 31 conflict plans and 35 conflict batch
observations matched PostgreSQL 18.7. Lint passed.
