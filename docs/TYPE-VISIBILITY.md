# Type visibility and physical metadata

Slice 485 adds pg_type_is_visible(oid), typnamespace, typlen and typarray
to the existing type inventory. Built-in array identifiers come from
the registered element types and PostgreSQL 18.7 pg_type.dat. Custom
types use the registry's allocated array identities. A companion array
belongs to the multirange. A type without an allocated array reports
zero. Named ranges and companions now use their catalog names in
format_type and qualify hidden public names.

The implicit pg_catalog path takes precedence over public. Visibility
for information_schema domains and public types considers their path
order. Unknown OIDs, dropped types and null arguments yield null.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/type_visibility.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/builtin_signatures.py && python3 tests/relation_visibility.py && python3 tests/regtype_enums.py && python3 tests/information_domains.py && python3 tests/user_ranges.py && python3 tests/multirange_names.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The 33 comparisons with PostgreSQL 18.7 passed, covering all 140
registered built-in rows, custom types, array links, search paths,
shadowing, result metadata and names. A separate check verified null
after DROP using each server's own companion OID. All six related
scripts passed. The multirange naming suite reports an existing
RowDescription before a constructor error. Both Rust 1.86.0 and
1.99.1 passed strict lint.

## Remaining limits

Visibility covers the registered inventory and supported search paths.
The engine does not accept explicit pg_catalog in SET search_path.
Some pinned array identifiers lack an executable codec and a pg_type
row. General type creation outside public and arbitrary schema search
paths remain unsupported. The full psql description query also requires
correlated subqueries and ACL metadata outside this slice.
