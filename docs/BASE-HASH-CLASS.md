# Default hash class for an integer-layout base type

Slice 528 registers the PostgreSQL 18.7 expressions.sql shell, input, output,
hash function, completed base type, binary casts and default hash class.
The focused comparison supplies a strict SQL equality routine and operator.
The full regression separately exercises non-strict procedural operators
and scalar array execution.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/base_hash_class.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/hash_opclasses.py && python3 tests/base_operators.py && python3 tests/create_cast.py && python3 tests/hash_functions.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

Scope is one default hash class per four-byte integer-layout user type,
one matching binary search operator returning boolean and one support
function returning integer. Other families, DROP OPERATOR CLASS, cascading
deletion and physical hash indexing of these types remain out of scope.
Class registration does not enable a hashed IN execution plan.

Append and preallocated WAL each matched 46 PostgreSQL observations.
Both preserved catalog identities across Squeal restart. The adjacent
suites also passed with 38 seeded hash class, 29 base operator and 46
cast comparisons per layout, plus 83 hash function observations.
Strict lint passed on Rust 1.86 and 1.99.
