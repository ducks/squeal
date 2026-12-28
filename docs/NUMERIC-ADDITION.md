# Numeric addition and subtraction

Exact decimal arithmetic accepts numeric arguments mixed with integer
or unknown literals. Carry, borrow, signs and display scales are handled
before casting to a floating-point destination. The existing 4,096-byte
rendering bound remains in force.

Run `make lint test` and `cargo build --bin squeal && python3 tests/numeric_product.py`
in the Nix shell. The PostgreSQL 18.7 comparison covers 32 reproducible
pairs of large signed decimals with exponents, geometric offsets,
formatting of zero, NaN and NULL, alongside the previous product cases.
