# Integer multiranges

The zero, single and variadic int4multirange constructors reuse the text
input normalization rules. Empty components disappear and touching or
overlapping components merge. A single NULL range produces NULL. A NULL
member among multiple arguments raises SQLSTATE 22004.

The predicates @>, <@, &&, <<, >>, &<, &> and -|- accept int4multiranges
paired with int4ranges in either order or with another int4multirange.
Containment and overlap scan the sorted components. Positional predicates
and adjacency compare the outer edges. The existing 64 KiB text limit
also bounds canonical output.

With the pinned PostgreSQL 18.7 reference in `.cache/reference`, all 139
queries matched on successful protocol frames or error SQLSTATE.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/int4multirange.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

This slice adds no multirange arithmetic, element predicates, new storage
format or index access method. The full rangetypes script remains open.

Rust 1.86 lint passed. The unit run passed 477 Rust tests (six ignored)
and 26 Python tests with the larger test stack.
