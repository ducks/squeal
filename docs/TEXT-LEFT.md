# Native left(text, int4)

The post custom fields index in the Discourse capture calls
`"left"(value, 200)`. Slice 011b106 implements the scalar function.
Ordinary index expression binding and dump replay remain separate work.

Plain `left`, quoted `"left"` and `pg_catalog.left` use the same built-in
function. Its PostgreSQL 18.7 procedure OID is 3060. The regproc display
quotes the name because it is a SQL keyword.

The count measures Unicode scalar values. A positive count keeps that
many characters, zero returns empty text, and a negative count removes
characters from the end. Either NULL argument yields NULL. The evaluator
truncates the owned string at a UTF-8 boundary. Even at the int4 limits,
work and retained storage are bounded by the input string.

The first argument accepts text, varchar, name and internal "char".
The second accepts int4 or int2. Unknown parameters infer text and int4.
Explicitly typed bigint counts and other unsupported signatures fail
with 42883.

## Reproduce

Run in the project Nix shell with the pinned PostgreSQL installation.

```sh
make lint test
cargo build --bin squeal && python3 tests/text_left.py
```

The live test compares rows and SQLSTATEs for 36 statements, including
non-ASCII text, combining marks, int4 extrema, view projections and the
200-character call. Two prepared conversations compare parameter OIDs,
result descriptors and execution frames for text and binary formats.
See the [qualification record](../evidence/milestones/011b106-text-left.json).
No upstream regression credit is claimed.
