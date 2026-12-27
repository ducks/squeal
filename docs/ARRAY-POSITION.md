# Finding an array subscript

Slice 011b125 adds two-argument `array_position` (OID 3277).
PostgreSQL catalog vectors start at zero. For example,
`array_position('3 1 2'::int2vector, 3::int2)` returns 0. Sorting by
this expression gives primary key declaration order even when column
numbers are not ascending.

A one-dimensional array keeps its own lower bound, which defaults to 1.
The function returns the first matching subscript, including when both
the search value and element are NULL. Empty or NULL arrays and absent
elements return NULL. Multidimensional searches fail with 0A000.

Supported searches cover int2vector, oidvector and native arrays of
signed integers, OID, text, varchar, boolean, UUID, bytea and date. Signed
integers compare across widths. General anycompatible coercion, other
element types and the optional start subscript remain open.

## Verification

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
cargo test --bin squeal inventory_functions_execute
cargo build --bin squeal && python3 tests/array_position.py
```

The function inventory unit test passed. All 30 PostgreSQL comparisons
matched the expected rows or SQLSTATE, including an extended query with
a typed parameter and binary result. For a constant multidimensional
input PostgreSQL reports 0A000 before RowDescription and Squeal reports
it after RowDescription. The test asserts this phase difference separately.
