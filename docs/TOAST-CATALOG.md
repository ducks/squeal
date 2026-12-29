# Heap overflow catalog identities

The table schema determines when `pg_class.reltoastrelid` needs a link.
The pinned UTF-8 heap layout uses an 8 KiB page, eight-byte alignment
and a 2,032-byte tuple threshold. The size estimate includes the tuple
header, null bitmap, alignment padding and worst-case field widths. It
uses the declared bounds for character, bit and numeric columns. Virtual
columns contribute no stored value. Partitioned parents have no heap.

A table needs at least one column with a storage policy that permits
overflow. If any stored field then has unknown maximum width or the
maximum tuple exceeds the threshold, creation reserves a second identity
from the relation OID allocator. The parent retains that identity in its
storage options. The linked `pg_class` row uses the parent's OID in its
name and has relation kind `t`. Changing options preserves the identity.
Storage options alone cannot make a narrow table eligible.

On opening an older catalog, Squeal allocates missing links for eligible
heaps and publishes the validated metadata through its existing migration
path. Existing links survive. Dropping a table removes its link. The
allocator and catalog memory limits still apply.

Squeal continues to store values in its own row format. This catalog
support does not implement PostgreSQL TOAST chunks, compression, indexes
or the complete set of storage parameters. Recursive ADD COLUMN and
implicit regclass coercion are separate changes needed for `create_misc`.
These checks confer no whole-file pass.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/toast_catalog.py && python3 tests/heap_options.py && python3 tests/relation_details.py && RUST_MIN_STACK=8388608 cargo test --bin squeal engine::toast'
```

The live probes matched PostgreSQL 18.7 on 29 catalog observations,
18 storage option observations and 13 relation detail observations.
The catalog probe also checked each server's links independently, including
identity allocation, rollback, drop and option changes. Squeal preserved
the same parent and overflow identities across restart.

Both focused Rust tests passed. They cover migration idempotence, duplicate
identity rejection and failure without partial creation when one OID remains.
