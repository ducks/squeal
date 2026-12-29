# Range constructors and operators

The PostgreSQL 18.7 `rangetypes` script exercises interval predicates on
thousands of stored integer ranges. Squeal now binds two- and three-argument
constructors for the built-in range types and for registered user ranges.
An omitted third argument means `[)`. Null endpoints are unbounded.
The binder checks matching range identities and exact element types for
membership. The shared operations cover endpoint access, containment,
overlap, adjacency, relative position, union, intersection, merge and
difference. Discontiguous difference and union results fail with SQLSTATE
22000.

Integer ranges keep their existing storage and wire formats. The evaluator
maps finite canonical int4 bounds into the same comparison representation
used for other range types. Set results go through the result type's
canonicalizer, including discrete successor and text length checks.

## Validation

Run from this branch with the pinned 18.7 build in `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_operators.py && python3 tests/user_ranges.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

The range checks compare successful wire frames and failure SQLSTATEs.
They include disjoint, empty, touching and unbounded range pairs and
typed predicates over generated table rows.
All 423 range checks matched. Existing user-range checks also matched on
both layouts (41 each). Lint passed with the earlier Rust 1.86 toolchain.
With the 8 MiB stack, 477 Rust tests passed, six were ignored and all 26
Python unit tests passed.

## Limits

A separate direct-column SELECT produced the expected interval values but
reported zero origin OID and attribute number. The differential table
probe compares computed endpoints. Column provenance remains open.

This slice leaves multiranges, range aggregates, general polymorphic
resolution and GiST range indexes open. Same-name public routine overloads
remain with the routine resolver. The upstream `rangetypes` file still
fails. These checks grant no additional full-file compatibility credit.
