# ARRAY constructors

Native `ARRAY[...]` expressions build array values from literals, columns and
parameters. Supported element types remain int4, int8, text, varchar and inet.
The existing common-type binder handles inferred types; untyped NULL/string
elements resolve to text unless another element supplies a supported type.

```sql
SELECT ARRAY[1, NULL, 3];
SELECT ARRAY[[1, 2], [3, 4]];
SELECT ARRAY[ARRAY[$1], ARRAY[$2]]::int[];
SELECT id FROM inputs WHERE id = ANY(ARRAY[1, 3]);
```

An explicit array cast supplies its element type recursively to direct nested
constructors, so empty arrays and parameters can be typed correctly. Elements
use explicit cast behavior in that context, including varchar truncation.
Without a target type, an empty constructor fails with 42P18. Ordinary nested
array expressions retain their independently bound types and are coerced through
the existing array cast path.

Both `ARRAY[[...],[...]]` and `ARRAY[ARRAY[...],ARRAY[...]]` create rectangular
multidimensional arrays. Child dimensions and lower bounds must match. The new
outer dimension starts at one; existing inner bounds are preserved. NULL/empty
child arrays produce an empty result if all children are NULL/empty. Mixing
them with nonempty children, or mismatching shapes, fails with 2202E.

Arguments evaluate through the normal expression engine before assembly. The
result uses existing typed array values, wire codecs and table storage. Boolean
and other unimplemented array element types, ARRAY subqueries and existing
unsupported CHECK/default expression forms remain explicit gaps.

## Bounds and qualification

The parser counts bracket shorthand and ARRAY-keyword nesting together against
the expression-depth limit. Constructors retain the six-dimension, 10,000-element
and 32 MiB logical value bounds. Aggregate operand payload is charged before
retaining each value; combining individually valid arrays cannot exceed the
element/payload limits unnoticed. Native capacity rejection is separate from
PostgreSQL semantic error parity.

```sh
nix-shell --run 'cargo fmt && make lint test test-array-constructors test-scalar-array test-sql'
```

The live constructor test compares values and result metadata, nested shapes,
common types, explicit casts, inferred parameters and text/binary prepared
results. It also inserts constructed arrays into real tables and exercises
ANY/ALL over constructor expressions. Native-only cases check combined element
counts, repeated parameter payload and mixed-syntax nesting. Pinned
parse_expr.c and execExprInterp.c define the reference behavior.

No new storage format is introduced. This completes the measured array syntax
needed by the captured view, but native view definitions and dependencies remain
unfinished. Full unchanged restore and actual Discourse boot are not qualified.
