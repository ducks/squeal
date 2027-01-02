# Statistics on composite field null tests

Slice 1362 binds direct IS NULL and IS NOT NULL tests to a composite column's
physical position and its field number. ANALYZE samples the Boolean
result, including the case of a null row. Reopening verifies the stored
name and position against the descriptor. Catalog entries expose the
expression statistics kind and the deparsed expression.

Both layouts matched 13 observations and 11 existing expression
statistics observations each. Three Rust tests passed, including
restored counts for present and absent values. Compound expressions and
using these samples for selectivity estimates remain outside this slice.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/field_statistics.py
python3 tests/expression_statistics.py
cargo test --bin squeal engine::multivariate
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
