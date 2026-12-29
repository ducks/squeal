# Scalar range polymorphism

Slice 417 resolves exact and compatible argument families independently.
Array elements, scalar arguments and range subtypes constrain a family.
Exact calls require equal types. Compatible calls can widen integer and
numeric values, including array elements. A range must already have the
selected subtype and all range inputs in a family must share an identity.
A range result must derive its identity from an input range.

The stored SQL body is parsed on declaration and bound against concrete
argument types at invocation. One trailing named OUT argument can declare
the scalar result. Routine identity uses inputs alone. The existing scalar
expression checks and call limits still apply.

Multiple outputs, INOUT, general table functions, multirange polymorphism
and arbitrary implicit casts are outside this slice. The catalog does not
expose output argument modes and names.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_polymorphism.py && python3 tests/routine_integration.py'
TMPDIR=/tmp nix-shell --run 'make lint'
```

All 47 observations matched PostgreSQL 18.7. This includes the 18 unchanged
statements from the polymorphic type section in rangetypes.sql and two
calls after restarting the native server. Checks compare rows, column
names, OIDs, type modifiers, completion tags, SQLSTATE, message, detail,
hint and position. Additional cases cover unknown literals, overloaded
functions, mismatched range identities, independent families, typed NULL
and array promotion. Routine integration passed 42 conversation comparisons,
16 SQLSTATE checks and six identity checks. No whole regression file credit
is claimed.
Strict lint passed.
