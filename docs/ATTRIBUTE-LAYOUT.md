# Attribute layout in type_sanity.sql

Slice 514 checks the PostgreSQL 18.7 pg_attribute section. The descriptor
generator reads pg_class and pg_attribute from a fresh cluster for the
registered catalogs, views and primary indexes. For user relations Squeal
derives counts from relation definitions and column layout from the type
catalog. The regression export uses the four pinned PostgreSQL index OIDs
from catalog.c independently of scans over pg_index.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/bootstrap_catalog.py'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/attribute_layout.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/catalog_oid_indexes.py && python3 tests/index_attribute.py && python3 tests/inherited_columns.py && python3 tests/regress_module.py && python3 tests/type_sanity.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 58 live comparisons and 28 restart checks matched. This includes the
six statements in the pinned section with normal regresslib path substitution,
positive and negative index OIDs, multiple inheritance and merged local
columns. The adjacent suites passed 15 catalog, 23 index attribute,
136 inherited column checks on each WAL layout, 77 regression module
and 72 type metadata comparisons. The restart corruption check rejected
conflicting inherited slots. Both strict lint runs passed.

This covers positive attribute numbers on the supported relations. It does
not create the full PostgreSQL catalog inventory. Existing stored children
predating this change lack the information needed to recover a local
declaration merged with an inherited field. New tables persist those slots.
The focused comparison does not establish whole-file compatibility.
