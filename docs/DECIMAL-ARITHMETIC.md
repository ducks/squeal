# Decimal division and rounding

The numeric operators `/` and `%` and the `div` and `mod` functions work
on signed decimal operands. Division uses PostgreSQL 18.7's leading
base-10000 group estimate for the result scale. The implementation
scales decimal coefficients with bounded integer arithmetic using
`num-bigint` 0.4.8. It computes the remainder at the larger input scale,
preserving the dividend's sign. Integer quotients truncate toward zero.
The numeric square root uses an integer square root of a scaled radicand
with one extra binary digit for final rounding.

`round` rounds decimal ties away from zero, including ties at negative
scales. `trunc` discards digits toward zero. The decimal overloads also
support `floor`, `ceil`, `ceiling`, `sign`, `numeric_inc`, `scale`,
`min_scale` and `trim_scale`.

## Checks

With pinned PostgreSQL 18.7 installed in `.cache/reference`:

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/decimal_arithmetic.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

Rust 1.86 lint passed. The unit run passed 477 Rust tests (six ignored)
and 26 Python tests with an 8 MiB test stack.

All 316 focused comparisons matched PostgreSQL, including 128 seeded
random operand pairs, signed half ties, the 1,000-place scale boundary,
square-root rounding, division by zero, nonfinite values and binary
results. The following existing checks also passed, covering 353 arithmetic
and formatting observations, 173 differential statements, wire protocol
comparisons and persistent sessions.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/numeric_infinity.py && python3 tests/numeric_product.py && python3 tests/numeric_powers.py && python3 tests/width_bucket.py && python3 tests/number_format.py && python3 tests/sql_differential.py --numeric-only && python3 tests/sql_differential.py --numeric-typmods-only'
```

## Limits

The existing 4,096-byte decimal representation limit still applies.
As in the pinned reference, division and square root select at most
1,000 fractional places. This slice does not extend fractional powers,
binary numeric parameter input, or the range of supported decimal
exponents. The complete upstream numeric script still has mismatches.
