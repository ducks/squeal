# Circle center function

The unambiguous circle_center function has OID 1472 and accepts an
untyped literal as a circle. The overloaded center still requires
disambiguation. Both share strict null handling and point extraction.
This addresses one projection in create_index. It does not establish
GiST access method coverage or a pass for the whole script.

Run from the repository root inside nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/geometry_circles.py && make lint
```

All 43 comparisons matched PostgreSQL, including the result column type,
typed rejection, catalog identity and point-distance ordering.
Lint passed.
