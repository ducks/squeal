# Numeric ranges

The PostgreSQL 18.7 `rangetypes` regression exposed missing `numrange`
constructors. Squeal now binds numeric endpoints and an optional text
bounds argument. Null endpoints are unbounded. Empty ranges and inclusive
singletons remain distinct. The constructor shares canonicalization with
range literals.

Typed numeric ranges support endpoint inspection, containment, adjacency,
overlap, positional comparisons, union, merge, intersection and subtraction.
Union and subtraction reject discontiguous results with SQLSTATE 22000.
Element containment requires a numeric operand.

The focused SQL unit tests exercise insertion, projection, boundary semantics
and failure codes. This slice leaves multirange constructors, range aggregates,
index support and broader polymorphic resolution open. It makes no new
upstream pass or durability claim.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

Lint passed with the earlier toolchain. With the 8 MiB test stack, 477 Rust
tests passed and six were ignored. Python passed 25 tests and skipped one.
The default test stack overflowed in the nested view depth test on the
current toolchain. No server stack or runtime configuration was changed.
