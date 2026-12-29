# Derived products and logarithm context

For an unsorted projection of two derived inputs with a right column
compared to a literal, Squeal can apply the restriction before expanding
the product. Both sources are evaluated once, in source order. The
restricted input drives the nested loop and the output preserves the
original column slots. The row budget still applies to the unfiltered
product. Predicates involving functions, both inputs or volatile arguments
stay on the ordinary path. SQL supplies no general ordering guarantee
without ORDER BY.

The one-argument numeric log and log10 functions are SQL wrappers in
PostgreSQL 18.7. Constant domain errors include the wrapper context.
Direct column calls use the inlined form. Constant recognition covers
literals, casts, signs and simple binary expressions.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/values_joins.py && python3 tests/numeric_logarithms.py'
```

13 derived join checks and 303 logarithm checks matched PostgreSQL,
including all 42 division and remainder rows in scan order. Rejection
checks for unsupported repeated scans also passed.
