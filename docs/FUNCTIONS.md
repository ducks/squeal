# Function inventory and regproc groundwork

Slice 007i2f routes scalar and table function dispatch through one inventory in
`src/server/sql/functions.rs`. Its identities come from PostgreSQL 18.7
`src/include/catalog/pg_proc.dat` and are checked against a running reference
server. Each registered function has an executable implementation:

| OID | Function | Supported call context |
| --- | --- | --- |
| 60 | booleq(bool, bool) | Scalar |
| 84 | boolne(bool, bool) | Scalar |
| 6210 | pg_input_is_valid(text, text) | Scalar, for supported types |
| 6211 | pg_input_error_info(text, text) | Table source, for supported types |

This does not add SQL-visible pg_proc or regproc support. Ordinary unsupported
functions remain errors. COALESCE, NULLIF, CASE, GREATEST and LEAST are expression
syntax, not entries in this function inventory. Type input routines such as
boolin are not advertised as SQL functions merely because casts use a boolean
parser internally.

## Reference findings for the next slice

`tests/regproc_reference.py` captures 31 PostgreSQL-only queries, including result
metadata and errors. The committed observation is
`evidence/milestones/007i2f-regproc-reference.json`; `squeal_qualified` is false.
The implementation reference is `src/backend/utils/adt/regproc.c`.

- Exact `-` and numeric zero display as `-`.
- Only nonempty all-digit strings take the numeric path. That path still calls
  oidin: `060` becomes OID 48 and `08` fails with 22P02. Signs, whitespace and
  hexadecimal prefixes instead enter function-name lookup.
- Names follow identifier quoting, case folding and qualification rules.
  `BOOLNE` resolves, but quoted `"BOOLNE"` does not. Whitespace around a valid
  name is accepted. Missing names produce 42883; malformed names produce 42602.
- Overloaded PostgreSQL names such as abs produce 42725. Squeal currently has
  no overloaded function inventory; it must not invent those functions or their
  ambiguity to match this reference observation.
- Existing procedure OIDs display names; unknown OIDs display numbers. Display
  therefore depends on the actual engine inventory, not the upstream inventory.
- Int4 casts reinterpret the signed bit pattern; int8 casts check unsigned range.
  Boolean casts fail even for NULL. Mixed regproc/OID expressions require their
  own type-resolution checks, including first-type preference in COALESCE.

Follow-up 007i2g implements the [regproc scalar](REGPROC.md) using this inventory,
including text/binary protocols and durable values. Next are catalog relations. Input
function identities for pg_type.typinput still need an executable design before
the catalog can advertise them. ActiveRecord initialization remains blocked at
the missing pg_type relation.

## Validation

```sh
nix-shell --run 'make test'
nix-shell --run 'make lint test-sql test-named-wire test-extended-wire test-upstream'
nix-shell --run 'python3 tests/regproc_reference.py > evidence/milestones/007i2f-regproc-reference.json'
```

83 Rust tests and six specification tests pass. All 576 existing exact SQL
comparisons, their protocol/script checks, 18 named-wire and 23 extended-wire
tests pass. The unchanged upstream boolean test passes in
`evidence/runs/1796159997716574705-2644361-squeal/report.json`.
The full schedule was not rerun; the verified whole-file score remains 2/235.
