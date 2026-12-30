# Multirange types in another schema

A public range can place its explicitly named companion in a user schema.
Squeal checks CREATE on both namespaces. The creator can use the public
constructor even when they lack USAGE on the companion schema. Resolving
the schema-qualified type requires USAGE. The catalog tracks schema names
through rename and rollback, checks for missing namespaces on recovery,
and rejects a schema drop with dependent multiranges.

In PostgreSQL 18.7 the constructor functions live in the range's schema
even when the multirange type lives elsewhere. Two multiranges with the
same local name in different schemas can therefore conflict on the
zero-argument constructor. The differential test checks this separately
from a duplicate type in the same schema.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/multirange_schema.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/multirange_names.py && python3 tests/schema_grants.py && python3 tests/schema_roles.py && python3 tests/regtype_enums.py && python3 tests/custom_multiranges.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

Both append (checkpoint interval 1) and preallocated storage (interval
1000) passed 73 observations each against PostgreSQL 18.7. These include
the GRANT on line 24 of test_setup.sql and all 12 original statements on
lines 727–738 of multirangetypes.sql. Comparisons cover rows, successful
column labels, command tags and SQLSTATE, plus primary errors, details,
hints and positions in the pinned block and the dependent schema drop.
The adjacent suites passed 56 naming and 199 custom multirange checks per
layout, 24 schema grant, 18 schema role and 61 regtype/enum checks. Both
Rust 1.86.0 and 1.99.1 passed strict lint.

## Remaining gaps

Custom schema type lookup requires explicit qualification. General type
search paths, custom-schema range creation, DROP SCHEMA CASCADE through
multiranges and full dependency diagnostics for multiple objects remain
open. The tests print column descriptions before errors separately.
Squeal emits one for a denied literal regtype lookup, while PostgreSQL
rejects the literal before that message. Both return 42501. This is
focused SQL and restart evidence. Full protocol, authorization, crash
safety and whole-script qualification remain separate.
