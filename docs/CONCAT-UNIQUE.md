# Concatenated unique keys

A two-column textcat call or parenthesized concatenation of text
columns stores both column positions and the expression spelling.
Index maintenance uses the joined value for duplicate checks. Either
null operand makes the key null. Recovery validates the stored column
positions and text types before reconstructing the key set.

Bare-column conflict targets cannot infer the expression. This slice
does not add expression-target inference or arbitrary nested text
expressions. Both operands must be direct text columns.

Both WAL layouts matched 50 observations against PostgreSQL 18.7,
including build and write failures, index definitions, null inputs
and recovery. Lint passed. At base 26b32dc1 the binary unit tests
passed 515 with six ignored and one stale unique ordering assertion,
corrected separately in slice 875.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/concat_unique.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
