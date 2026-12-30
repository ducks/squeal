# Procedure metadata

The pg_proc snapshot includes pronargdefaults, proargdefaults, probin,
prosqlbody, proallargtypes, proargmodes and proargnames. Registered
signatures have no default arguments. Named inputs, OUT, INOUT and
TABLE arguments are reflected from the stored definition. Pure OUT
positions are now persisted so interleaved inputs remain in order after
restart. Existing definitions without positions place pure outputs last.
Array bounds start at one, independently of the zero-based oidvector.

The C library comes from the stored module path or extension identity.
Two builtin SQL wrappers and SQL RETURN bodies expose SQL source in
pg_node_tree values, following the existing pg_attrdef representation.
Validation covers nullability of this field. PostgreSQL's internal
parse-tree serialization, argument default expressions and variadic
function definitions remain outside this slice.

Run from the repository root with the pinned reference build available.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/routine_languages.py && python3 tests/range_outputs.py && python3 tests/regress_module.py && python3 tests/type_sanity.py'
TMPDIR=/tmp nix-shell --run 'make lint'
```

The reference comparison matched all 598 registered builtin procedure
rows for the selected fields, seven user-defined routines including
restart and ten unchanged pg_proc checks extracted from opr_sanity.sql.
Adjacent runs matched 51 range output observations, 78 module
observations including the loaded C library path and 79 type checks.
Strict lint passed. No complete upstream file pass is claimed.
