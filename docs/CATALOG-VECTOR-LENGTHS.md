# Catalog vector lengths

array_length reads the single stored dimension of int2vector and
oidvector. Invalid dimensions and null inputs yield null. Casting
oidvector to regtype[] uses the zero-based oid[] representation and
the normal per-element cast.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/catalog_vectors.py && python3 tests/vector_comparisons.py && python3 tests/regtype_arrays.py && make lint`.
The append and preallocated layouts matched all 120 observations
including empty vectors and pg_proc arguments. The 67 comparison and
11 regtype array checks also passed. The broader opr_sanity script
requires additional catalogs and correlated queries.
