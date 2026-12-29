# Large decimal values

Slice 365 supersedes the 4,096-byte numeric rendering limit. Finite numeric
values use the shared decimal representation with at most 131,072 whole
digits and 16,383 fractional digits. Text input allows 147,487 bytes,
including space for signs and exponent notation. Storage and result budgets
still charge for expanded output. Out-of-range values report SQLSTATE 22003.

Rounding and truncation clamp requested scales before indexing the significant
digits. Multiplication uses exact integer coefficients and rounds the product
once if the combined scale exceeds 16,383. Addition skips common implicit
trailing zeros. Division cancels shared powers of ten before converting to
integers. Integer powers of ten move the decimal point directly. Scientific
formatting extracts only the leading digits needed for rounding.

## Limits

Expensive arithmetic has a separate work limit. Multiplication permits up
to 32,768 significant digits across the two operands. Division, square root,
logarithms and powers check their working widths before bigint conversion.
Oversized calculations can fail with SQLSTATE 54000 even when the result
would fit. Existing precision limits on transcendental functions remain.
A complete numeric.sql pass is still open.

## Evidence

Run with the pinned PostgreSQL 18.7 reference installed under
`.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && RUST_MIN_STACK=8388608 cargo test --bin squeal numeric::'
TMPDIR=/tmp nix-shell --run 'python3 tests/large_decimals.py && python3 tests/numeric_product.py && python3 tests/decimal_arithmetic.py && python3 tests/numeric_powers.py && python3 tests/number_format.py && python3 tests/numeric_series.py && python3 tests/numeric_exp.py && python3 tests/numeric_logarithms.py && python3 tests/numeric_storage.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/numeric_storage.py'
```

Squeal matched 37 large-decimal checks on the live reference, including
text and binary results at maximum width, scale boundaries, overflow,
high-exponent series, division and full-scale products. Three Squeal-only
checks verified explicit rejection of costly calculations. The adjacent
suites matched 86 product, 316 arithmetic, 135 power, 124 formatting,
30 numeric series, 194 exponential and 301 logarithm observations.
Seven focused Rust tests passed. All four storage tests passed after adding a maximum-width value recovered
through WAL and checkpoint restarts.
