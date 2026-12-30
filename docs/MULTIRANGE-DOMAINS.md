# Domains over integer multiranges

A public domain over int4multirange can have one check comparing lower(value)
or upper(value) with a signed int4 constant using <, <=, > or >=. The
comparison uses the first lower or last upper bound after sorting, merging
and discrete endpoint conversion. For example, the inclusive upper bound
of [2,9] becomes 10. An empty multirange, a missing bound on the checked
side or a null input gives SQL NULL, which passes the check.

The catalog records the base type, domain identity and optional check.
Casts, writes and recovery use the registered definition. The predicate
binder recognizes domain inputs while retaining the checked expressions
for evaluation. Domain failures report SQLSTATE 23514 and the generated
constraint name.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_domains.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/range_domains.py && python3 tests/int4multirange.py && python3 tests/domain_range_subtype.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The test includes the four original statements on lines 664–667 of
multirangetypes.sql. It compares ordered rows, column labels, command tags,
SQLSTATE, primary errors and constraint names with PostgreSQL 18.7.
Append storage reopens after checkpointing every commit and preallocated
storage reopens with a checkpoint interval of 1000.

Each layout passed 62 comparisons. Related suites passed 21 range domain,
139 integer multirange and 19 domain subtype cases. Rust 1.86.0 and
1.99.1 passed strict lint. The first run timed out waiting for a DROP DOMAIN
response while parallel builds were active. A repeat with the original
client deadlines passed.

## Scope

Arbitrary expressions, named and multiple checks and other multirange base
types remain open. The checks cover text results and ordinary restart.
They do not qualify binary protocol support, crash safety or a whole
upstream regression file.
