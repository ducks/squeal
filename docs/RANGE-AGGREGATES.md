# Range aggregates

`range_intersect_agg` folds each non-NULL input into the current intersection.
It preserves the input range type, including registered custom ranges.
`range_agg` collects the components, sorts them and merges touching or overlapping
intervals. Its result is the matching multirange. Both aggregates accept
built-in multirange inputs, support GROUP BY and FILTER, and return NULL
when no non-NULL input survives. Empty ranges are real inputs. An empty union
is `{}` and an empty range intersection is `empty`.

The executor charges union components to the aggregate budget and records
the peak size of each intersection. The canonical multirange text limit
is 64 KiB. The new built-in multirange values support bounded text input
and text or binary result formats. Their range endpoints retain native
types until wire encoding. Integer multiranges continue to use their
existing canonical text representation.

Multirange table columns, custom multirange result types, general multirange
operators and binary multirange parameters remain unsupported. These changes
give no new durability or whole-file compatibility credit.

## Validation

From a checkout with the pinned PostgreSQL 18.7 reference at `.cache/reference`:

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_aggregates.py && python3 tests/int4multirange.py && python3 tests/range_operators.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

All 232 aggregate comparisons matched PostgreSQL on wire frames or error
SQLSTATE, including prepared statements with binary results. Four additional
Squeal-only checks verified explicit rejection of table storage, custom
multirange results and oversized output. The existing 139 integer multirange
and 423 range operator comparisons passed. Rust 1.86 lint passed. The unit
suite passed 477 Rust tests (six ignored) and 26 Python tests with the
larger test stack.
