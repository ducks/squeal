# Qualified column inference

An explicit C collation or text_pattern_ops operator class constrains
the matching index position. Unqualified terms accept either setting.
Repeated columns count once for the key set, while each occurrence
contributes its own requirements. EXPLAIN and execution share the
resolver. Expression targets, predicates and other explicit classes
are still unsupported.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/unique_pattern.py && python3 tests/conflict_explain.py && python3 tests/conflict_batch.py && make lint
```

66 observations matched PostgreSQL per WAL layout through restart.
The 13 conflict plan and 35 batch comparisons matched. Lint passed.
