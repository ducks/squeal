# Constraint and expression dependencies

Slice 864 derives constraint links from catalog identities, tracks ordinary attributes and supported expression inputs, and emits each dependent column once per index. An expression-only index also references its relation. pg_describe_object recognizes constraint and materialized view objects.

All 12 comparisons matched PostgreSQL 18.7. These include an adopted primary key, lower(text) unique expression, repeated keys, a materialized view and concurrent replacements. Predicate and expression column discovery is limited to supported stored expressions. Additional function, operator and collation dependencies remain open.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/index_depend.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
