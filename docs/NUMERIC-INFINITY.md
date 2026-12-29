# Signed numeric infinity

PostgreSQL 18.7 accepts signed inf and infinity in unconstrained numeric
values. Squeal stores each sign separately and orders negative infinity
below finite values, then positive infinity, then NaN. Existing finite
numbers and NaN retain their string serialization. Numeric precision
constraints reject either infinity with SQLSTATE 22003.

The engine handles special values in addition, subtraction, multiplication,
integer-divisor division, power, width_bucket, hashing and float conversion.
It emits PostgreSQL's numeric binary result headers, including the display
scale bits in an infinity header. Nonfinite float4 and float8 inputs can be
cast to numeric. Finite float inputs still fail explicitly with 0A000.
General decimal divisors, arbitrary fractional powers and binary numeric
parameters remain unsupported in this slice. No complete upstream script
pass is claimed.

## Evidence

The following checks used the pinned PostgreSQL build at `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_infinity.py && python3 tests/numeric_storage.py && python3 tests/width_bucket.py && python3 tests/numeric_product.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 115 infinity comparisons, 24 bucket checks and 86 product observations
matched PostgreSQL. The infinity probe compares wire frames, SQLSTATEs,
messages and details. All three storage tests passed, including process
restart with infinities, NaN and a scaled finite value at checkpoint
intervals 1 and 1000. The unit suite passed 477 Rust tests with six ignored
and all 26 Python tests. Lint passed on Rust 1.86.
