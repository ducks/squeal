# Composite range bounds

Slice 422 supports user ranges over named composites with one to 128
`int4` fields. The type registry keeps both subtype OID and field count.
The count lets the storage reader decode records before the registry is
available. Catalog validation checks the count and field types against
the named definition.

The constructor binds row expressions to the subtype fields. Bounds
compare left to right, with null fields sorting after non-null fields.
An unbounded endpoint remains distinct from a row containing null fields.
`lower` and `upper` retain the named type. The single-argument
`row_to_json` uses that type's attribute names or numbered names for
anonymous rows, and reuses the supported scalar JSON writer.

Type USAGE initially belongs to PUBLIC. The ACL supports revocation and
grants on the composite. Creating a range also checks effective membership,
ownership, superuser status and schema creation rights. DROP TYPE inspects
the subtype dependency. CASCADE removes dependent range definitions and
their ownership records in the staged catalog, and reports the affected
objects. A range cannot be added as a field of its own subtype.

## Limits

Mixed attribute types and quoting or escaping within integer record fields
are unsupported. This slice handles direct type dependencies. A cascade
that would require removing columns of other tables is still restricted
by catalog validation. General ALTER TYPE ADD ATTRIBUTE, non-bootstrap
grant administration, composite range indexes and the two-argument JSON
formatter remain outside this slice.

## Evidence

The comparison uses a shared pinned PostgreSQL 18.7 reference tree and
an existing debug target from slice 418. The worktree's `target/debug`
points to that target's debug directory. With a private Cargo target,
omit both `CARGO_TARGET_DIR` assignments.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && CARGO_TARGET_DIR=/tmp/squeal-418/target cargo build --bin squeal && python3 tests/composite_ranges.py && python3 tests/typed_tables.py && python3 tests/create_operator.py && python3 tests/range_subtypes.py && CARGO_TARGET_DIR=/tmp/squeal-418/target RUST_MIN_STACK=8388608 make lint'
```

The focused comparison covers the two original `rangetypes.sql` sections
for subtype permissions and composite bounds, plus a three-field range,
typed field access, text and binary I/O, NULLs, restricted drop and
restart. The test first applies the public schema grant from test_setup.
It checks row values, command tags, SQLSTATEs, primary messages and
cascade notices, without claiming a complete regression file pass.

All 51 observations matched per layout, using checkpoint recovery on append
and WAL replay on preallocated storage. The neighboring comparisons matched
31 typed table checks, 41 operator checks and 110 range subtype observations
per layout. Formatting, strict Clippy and spec checks passed.
