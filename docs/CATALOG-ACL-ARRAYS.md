# Catalog array expressions

Slice 262 supports a single correlated equality or ANY key in an ARRAY
subquery with local AND restrictions, an expression output, and ordered
lookup. Each outer key probes the bounded list of inner value-key pairs.
Equality uses a single-element key set. Null keys do not match. The scalar
binder descends left-associative trees before entering the scalar dispatch
frame so deeply nested formatting expressions retain less stack.

array_length reads the requested stored dimension. array_to_string and
array_length also decode catalog ACL arrays through the existing array
parser. pg_get_userbyid returns a name from the statement's role map or the
PostgreSQL fallback spelling for an unknown OID.

The supported nested ARRAY subset requires one table, one leading key
predicate and no grouping, limits or set operations. The scope of named
privileges is documented in [Table grants](TABLE-GRANTS.md).

## Verification

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/catalog_acl_arrays.py
python3 tests/psql_policies.py
make lint test
```
