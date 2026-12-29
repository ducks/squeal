# SQL number pictures

The shared number formatter now accepts numeric, real and double precision
arguments alongside integers. Decimal formatting uses the engine's exact
rounding before placing signs, groups and mandatory digits. Floating-point
output limits fractional places to the precision available after printing the
whole part. The decimal separator and grouping conventions follow the C locale.

`to_number(text, text)` extracts digits, signs, separators and implied decimal
scales with the same token vocabulary. Roman input is validated by converting
the parsed value back to its canonical representation. The parser preserves
fractional scale from the input. A NULL argument yields NULL.

## Checks

With PostgreSQL 18.7 in `.cache/reference`, the following checks passed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/number_format.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 124 differential queries matched PostgreSQL wire frames for successes and
SQLSTATE, message and detail for expected failures. The queries include all
3,999 Roman numeral round trips, exact decimal ties, scientific notation and
invalid format combinations. Rust passed 477 tests with six ignored. Python
passed 26. Lint passed under Rust 1.86.

## Limits

Decimal precision is bounded by Squeal's numeric representation. Scientific
output supports a single leading 9 and up to 64 fractional 9 positions.
Scientific input, non-C locales and the B modifier remain unsupported.
Input masks are limited to 4,096 bytes and 1,000 numeric places. Unusual
literal and malformed input combinations have not been exhaustively compared.
The full upstream numeric file still has unrelated gaps. These checks confer
no additional full-file pass.

`TMPDIR=/tmp nix-shell --run 'make lint'` with Rust 1.99 remains blocked by
existing diagnostics, including the deprecated atomic operation in uuid.rs.
No diagnostic referenced the number format modules.
