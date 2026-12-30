# Operator kinds and catalog shape

Slice 536 follows PostgreSQL 18.7 pg_operator.h and pg_operator.dat.
The six built-in bigint comparisons live in pg_catalog. Supported custom
operators live in public. A missing left operand means a prefix operator,
including for unresolved peer declarations. The catalog exposes all 15
ordinary columns in attribute order. Explicit ctid and tableoid references
remain available separately from wildcard projection.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/operator_kinds.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/operator_links.py && python3 tests/create_operator.py && python3 tests/operator_ddl.py && python3 tests/base_hash_class.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The focused test includes nine SELECTs from the pg_operator section of
opr_sanity.sql and registers the binary_coercible helper from test_setup.
The built-in inventory remains limited. Missing catalog descriptions,
other operator families and the separate aggregate checks are outside
this slice. No full regression file pass is claimed.

All 22 focused observations matched PostgreSQL, including both wildcard
forms, joined commutator and negator links, a prefix signature, shell
metadata and rollback. The adjacent comparisons also matched for 14
operator link, 41 operator creation and 34 operator DDL checks. Each
WAL layout matched 46 base hash class checks and retained its linked IDs.
Both strict lint runs passed.
