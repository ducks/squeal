# Multiranges over arrays, composites and bit strings

Slice 482 registers companion multiranges for ranges over int4 arrays,
named int4 composites and varbit. Components use their existing subtype
comparison and canonical text codec. The composite recursion check now
follows a multirange to its underlying range before checking the subtype.
Legacy catalogs without allocated companion identities remain unchanged.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal'
TMPDIR=/tmp nix-shell --run 'python3 tests/multirange_subtypes.py && python3 tests/range_subtypes.py && python3 tests/composite_ranges.py && python3 tests/custom_multiranges.py && python3 tests/multirange_names.py && python3 tests/multirange_storage.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal multirange'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The PostgreSQL 18.7 comparison passed 41 observations per layout,
including all 12 statements in the array, composite and varbit blocks
of multirangetypes.sql. It uses the prerequisite CREATE TYPE statements
from rangetypes.sql. Tests cover containment, field names in JSON,
self-inclusion, cascade notices, EXCEPT, aggregation and restart with
append checkpointing every commit and preallocated storage before the
1000-commit checkpoint. Comparisons include rows, successful column
labels, command tags, error SQLSTATE and notice and error messages.
The five related suites passed 110, 51, 199, 56 and 212 comparisons
respectively per layout. Strict lint passed on Rust 1.86.0 and 1.99.1.
All three multirange storage unit tests passed.

## Remaining limits

For reversed constant array bounds Squeal sends RowDescription before
the error. PostgreSQL sends the error first. The test reports this
difference separately. These checks do not establish wire parity or a
whole-file pass. Composite support remains limited to homogeneous int4
records. Parallel worker remapping is outside this engine's execution model.
