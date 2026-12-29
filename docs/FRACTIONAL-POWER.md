# Decimal powers

Slice 361 extends numeric `power` and `^`. Signed 32-bit integer exponents
use exponentiation by squaring with scaled integer coefficients. Negative
exponents take a reciprocal before final rounding. Fractional and larger
exponents use the decimal logarithm of the magnitude and the shared
exponential routine. For negative bases the parity of an integral exponent
determines the sign. The floating-point estimates select display scale
and guard against excessive output sizes.

## Evidence

Run with the PostgreSQL 18.7 reference under `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt --check && cargo build --bin squeal && python3 tests/numeric_powers.py && python3 tests/numeric_exp.py && RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 135 power and 194 exponential comparisons matched. Cases include
negative exponents, near-unit bases with large exponents, domain errors,
overflow, underflow, seeded operands, and powers of ten using logarithms
of inputs rounded to 200 decimal places. Lint passed using the earlier
Nix package set. The unit suite passed 478 Rust tests and 26 Python tests
with six Rust tests ignored.

## Limits

The 4096-digit representation bound and 1000-place output scale cap
remain. Finite guard precision may affect the last digit near rounding
boundaries. These comparisons cover a subset of numeric.sql. Repeated
VALUES scans and extreme input sizes still need separate coverage.
