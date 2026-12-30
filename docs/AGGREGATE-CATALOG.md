# Builtin aggregate metadata

Slice 535 registers pg_aggregate (2600), its primary index (2650), and
the corresponding bootstrap descriptors. The static relation carries all
22 columns from the pinned PostgreSQL 18.7 definition. The generator
selects input families from the builtin aggregate binder and follows
all eight procedure links, including the moving transition, inverse and
final functions. It preserves NULL initial values separately from strings
and zero procedure OIDs separately from NULLs.

The inventory covers 74 aggregate signatures and 108 distinct support
procedures. The pg_proc rows expose aggregate kind and the existing
signature, implementation and language fields. regproc resolves unique
names and qualifies ambiguous ones using the pinned overload inventory.
The generated catalog does not authorize direct support function calls.
Aggregate execution continues through the existing Rust evaluator.

These descriptors cover builtin aggregates in the supported families.
User-defined aggregate definitions, unsupported overloads, transition
function execution, ordered-set aggregates and general moving window
execution remain outside this change. Some sort operators and transition
types are only available as OIDs. No complete opr_sanity pass is claimed.

## Reproduction

Regenerate from the pinned installation when changing the inventory.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/bootstrap_catalog.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/aggregate_catalog.py --write'
```

Validate the committed data and compare live queries.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/aggregate_catalog.py'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```

All 74 aggregate rows and 182 procedure rows matched, as did the
aggregate-to-procedure join, regclass and regproc lookups and nine
unchanged queries from opr_sanity.sql at lines 854, 868, 943, 1045,
1054, 1064, 1075, 1087 and 1159. Other queries still encounter missing
catalog ctid, unsupported correlated membership and binary_coercible,
and limits on multiway joins.

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/type_sanity.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/attribute_layout.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/routine_languages.py'
```

All 79 type comparisons and 59 attribute observations plus 29 restart
checks matched. Language metadata matched for 589 builtin and four
user routines.
Lint passed on Rust 1.99.1 and 1.86.0.
