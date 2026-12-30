# Bounds for arrays and catalog vectors

Array dimensions, lower bounds, upper bounds and lengths now share the
same dimension lookup. Ordinary empty arrays have no dimensions.
int2vector and oidvector have one zero-based dimension even when empty.
Out-of-range dimension numbers and null arguments return null.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/catalog_vectors.py && python3 tests/publication_catalogs.py && python3 tests/builtin_signatures.py
make lint
```

The PostgreSQL 18.7 comparison matched 138 vector and array observations
on both storage layouts, including restarts, empty vectors, nulls,
explicit multidimensional bounds and pg_proc signatures. The publication
suite matched 22 observations. The functions use the existing supported
array representations. Catalog columns absent from Squeal still need
independent implementation.
