# Numeric exponential

Slice 358 adds `exp(numeric)`. PostgreSQL 18.7 uses a rounded estimate of
log10(e) to choose display scale. At 2.302585092994045 the last digit of that
constant changes the scale. Squeal matches this estimate and uses integer
fixed-point arithmetic to evaluate the result. It halves the absolute argument
to at most 1/32, sums the exponential series, squares back and takes a
reciprocal for negative inputs before rounding to decimal.

## Evidence

With the pinned PostgreSQL 18.7 reference installed under `.cache/reference`,
these commands passed in the slice worktree.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_exp.py && python3 tests/numeric_logarithms.py && RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

Squeal matched PostgreSQL in 194 exponential comparisons and 301 logarithm
comparisons. Exponential cases include seeded decimals, scale boundaries,
nonfinite inputs, overflow and underflow, overload resolution and binary
results. The unit suite passed 478 Rust tests with six ignored and 26 Python
tests. Lint used the previous Nix package set as in [NUMRANGE](NUMRANGE.md).

## Limits

Numeric representation limits still apply. Display scale is capped at 1000
and the shared helper accepts input scales from -8192 through 8192. Finite
working precision leaves possible last-place differences near rounding
boundaries. These focused comparisons establish no whole-file numeric.sql
pass.
