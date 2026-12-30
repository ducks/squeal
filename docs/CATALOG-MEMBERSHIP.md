# Catalog membership and correlated references

The subquery binder converts OIDs to the inner projection's reference
variant for membership and equality correlation. A reference probe into
an oid column converts in the opposite direction. Unknown literals first
resolve through oid equality. NULL keys, empty subqueries and duplicate
keys continue to use the existing set and correlation semantics.

The regprocedure resolver now reads the type support procedure inventory
for input signatures and display. This includes shell_out(void) and the
existing access method handlers. Signature lookup alone cannot authorize
a routine call. Comparisons between distinct alias types are outside
this slice.

## Validation

Run in the Nix shell with the pinned reference installation

```sh
cargo build --bin squeal
python3 tests/correlated_exists.py && python3 tests/in_subqueries.py && python3 tests/correlated_arrays.py && python3 tests/correlated_scalars.py && python3 tests/reg_aliases.py && python3 tests/relation_details.py && python3 tests/type_sanity.py
make lint
```

The focused comparisons include the unchanged aggregate NOT EXISTS
statement at opr_sanity.sql lines 861–864, a positive aggregate probe,
both directions of the type input linkage, and null and empty sets.
The complete cstring check at lines 298–304 now executes. On clean
databases it returned 19 rows on Squeal and three on PostgreSQL because
16 pseudo-type descriptors are absent from Squeal's pg_type. The
automated cstring comparison covers six registered procedure IDs.
The full opr_sanity file still fails.

Strict lint passed. The suites above matched 40, 69, 39, 53, 66, 21
and 79 PostgreSQL observations respectively.
