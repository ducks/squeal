# Decimal logarithms

Squeal resolves unary ln, log and log10 calls on numeric values to
numeric. Unary integer and floating arguments select double precision.
The two-argument log(base, value) coerces compatible inputs to numeric.

Decimal logarithms decompose the exact input into a power of two and a
fraction between one and two. The fraction's logarithm uses the odd
power series for twice the inverse hyperbolic tangent at (x-1)/(x+1).
The series argument is at most one third. Bounded fixed-point arithmetic
uses num-bigint 0.4.8 and 64 extra bits. Floating-point estimates only
choose the display scale. Close to one, the position of the first
significant decimal digit of x-1 determines that estimate.

For arbitrary bases the two logarithms are rounded independently with
eight extra significant decimal places before division. The result scale
is capped at 1,000 places as in PostgreSQL 18.7. The engine rejects
intermediate logarithms requiring over 3,100 decimal places with 54000.
Existing input and expanded decimal size bounds apply. Approximation at
the last digit is possible near rounding boundaries. General exponential
and nonintegral power evaluation remain outside this slice.

## Validation

Use the pinned PostgreSQL 18.7 build in `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --offline --bin squeal && python3 tests/numeric_logarithms.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 301 checks matched PostgreSQL, including 200 deterministic pairs of
decimal inputs, values near one, 1,000-place results, domain diagnostics,
NaN, infinities and prepared queries with binary and text output.
The unit suite passed 477 Rust tests (six ignored) and 26 Python tests.
Lint passed with Rust 1.86. The full numeric regression still has other
gaps and earns no additional compatibility credit from these probes.
