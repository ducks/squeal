# Type modifiers in views and verbose plans

Slice 515 accepts the OID form of pg_get_viewdef used by psql. The
single-source pretty-printer resolves the stored table identity, prints
numeric precision and scale or character length, and omits an unmodified
cast when its input already has that type without a modifier. Output aliases
remain visible.

The pg_rewrite projection includes native view SELECT rules and the engine's
table write rules. It derives local rule identifiers from the relation OID
and event slot, allowing one rule per event under the existing storage
contract. Pretty pg_get_ruledef supports the same view projections and
unconditional DO NOTHING rules. PostgreSQL node trees, permanent rule OID
allocation across drop and recreation, arbitrary rule actions, and non-pretty
printing remain unsupported.

Verbose plans use the table scan and the inlined projections. Fixed-width
character unique keys share the lazy per-snapshot sorted positions used by
enum keys. Comparison strips padding, including for the length-removing
bpchar cast. The scalar IN printer uses the bound comparison type and
constant array elements. It never evaluates the volatile left expression.
When mixed IN arguments lack a common array type, the binder checks them
individually to diagnose the first absent comparison operator.

## Validation

The pinned psql client produced identical output against PostgreSQL 18.7
and Squeal for lines 49–95 of expressions.sql. This includes both verbose
view descriptions, four plans and the point-versus-box IN error. Extra
comparisons covered populated views, renaming the base table, creation and
removal of a write rule, duplicate padding semantics in probes, index refresh
after insert, missing keys, NULL array elements and NOT IN.

Both strict lint runs passed with Rust 1.99.1 and 1.86.0. The related probes
passed 24 write rule checks, 34 column catalog checks per WAL layout,
123 time zone checks, 893 scalar array comparisons and 23 view DDL conversations.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/bootstrap_catalog.py'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/expression_plans.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/write_rules.py && python3 tests/column_catalogs.py && python3 tests/at_local.py && python3 tests/scalar_array.py && python3 tests/view_ddl.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```

## Limits

Verbose table output currently covers simple unaliased public relations
with one condition or filter per category. Scalar membership output needs
one homogeneous numeric group with literal or cast elements. The view
printer omits redundant table aliases on simple single-source projections.
Renaming a referenced column remains restricted. No full-file or durability
credit is claimed for this probe.
