# Uppercase unique expressions

Store uppercase key positions separately from lowercase positions. Use
the same ASCII conversion as scalar upper in the pinned C locale. Match
inference by column, expression, requested collation and operator class
at each position. Other locale-specific casing remains unsupported.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/unique_pattern.py && python3 tests/coalesce_arbiter.py && python3 tests/conflict_explain.py && make lint
```

For each WAL layout 105 unique pattern observations and 18 COALESCE
observations matched PostgreSQL 18.7. The 26 conflict plan checks and
lint passed. This covers mixed expressions and restart. Other expressions
still require separate inference support.
