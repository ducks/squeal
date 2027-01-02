# Integer vector I/O

The configured regression module can define a 16 byte by-reference type
with an int4 element. Its input parses at most four signed decimal words
and fills missing words with zero. Its output joins the four values with
commas. Squeal retains canonical text and the catalog layout independently.
pg_type reports the element type, raw subscript handler, category and
preferred flag. Built-in category mappings come from PostgreSQL 18.7
pg_type.dat. Overload resolution for custom preferences and subscripting
these values remain open.

From nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
python3 tests/fixed_io.py && python3 tests/implicit_shell.py && python3 tests/base_dependencies.py && make lint
```

Both WAL layouts matched PostgreSQL 18.7 on 21 fixed-type observations
including restart, 12 implicit shell cases and 11 dependency checks.
The first create_type difference moved to a column reference in a
function result type. Additional attribute_layout validation identified
a missing TOAST index descriptor in the base branch, tracked by 1065.
