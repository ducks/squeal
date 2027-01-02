# Multi-column row expansion

Bind a single qualified star inside a ROW assignment by field position.
Check width after resolving the source qualifier. Mixed star and scalar
sources fail explicitly. Physical column reordering in partition leaves
still needs a logical mapping.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/row_assignment.py && python3 tests/conflict_batch.py && make lint
```

Matched PostgreSQL 18.7 on 24 assignment and 35 conflict batch observations,
including arity errors and simultaneous swaps. Lint passed.
