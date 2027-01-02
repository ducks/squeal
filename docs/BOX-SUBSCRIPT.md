# Box corner subscripts

The zero-based raw subscript reads the canonical high corner at zero and
low corner at one. The resulting point can be subscripted again to select
an axis. NULL and out-of-range subscripts return NULL. Assignment and
slicing remain unsupported. The implementation uses the same geometric
reader as other box operations.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/box_subscript.py
python3 tests/polygon_operators.py
make lint
```

Lint passed. All 11 box checks and 73 polygon observations matched
PostgreSQL. The unchanged create_index file still needs other index plans.
