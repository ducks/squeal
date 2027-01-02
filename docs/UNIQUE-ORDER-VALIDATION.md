# Descending unique validation

The invalid-order unit test now rejects a second direction and repeated
null placement on unique keys. Each failure leaves the serialized
catalog untouched. The positive case creates a descending unique key,
inserts one row, checks that a duplicate raises SQLSTATE 23505 and
validates the catalog.

The local integration with slice 871 passed 516 unit tests, six
ignored. This assertion change concerns unique constraints and leaves
physical scan ordering outside its scope.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
RUST_MIN_STACK=8388608 cargo test --bin squeal
make lint
```
Lint passed.
