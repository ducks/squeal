# Index expression result types

An ordinary expression key may concatenate two direct text columns.
The result is stored and described as text. A row constructor binds
its inputs before the engine rejects an anonymous record key with
SQLSTATE 42P16. The failed definition leaves its name available.

This does not expand the predicate grammar. Composite expressions
other than the supported direct operands remain outside this change.

Both WAL layouts matched 11 observations against PostgreSQL 18.7.
Lint passed and 516 binary unit tests passed with six ignored.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_expression_types.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
