# Lateral input diagnostics

Slice 379 supports one typed array argument to `unnest` in FROM. It
returns elements in storage order, including NULL elements. A NULL or
empty array supplies no rows. Each correlated call to
`pg_input_error_info` evaluates both the input and the requested type
against the current preceding row. Calls with no input references
remain independent scans. Aliases and column lists apply to both
functions.

```sql
SELECT str, pg_input_is_valid(str, 'integer') AS ok, e.message, e.sql_error_code
FROM unnest(ARRAY['1', 'bad', NULL]::text[]) AS str,
     LATERAL pg_input_error_info(str, 'integer') AS e;
```

## Evidence

The slice used the debug target from an earlier worktree with
`target/debug` linked to that target's debug directory. In a standalone
checkout, use the default target directory instead. The pinned PostgreSQL
18.7 reference was available under `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'CARGO_TARGET_DIR=/tmp/squeal-369/target cargo build --bin squeal && python3 tests/lateral_input_info.py && python3 tests/jsonpath_encoding.py && python3 tests/oid_input.py && python3 tests/lateral_values.py && python3 tests/view_join_volatile.py'
```

Squeal matched 21 live comparisons for array expansion, diagnostics,
aliases, parameterized arrays, text and binary responses and error codes.
Two additional checks verified rejection of multiple unnest arguments and
a correlated product over 10,000 rows. The adjacent suites matched 113
JSONPath encoding observations, 74 OID and integer input observations
and 20 lateral VALUES checks. The volatile view suite reported nine
row comparisons, eight SQLSTATE checks, 20 reuse checks and 12 prepared
executions with no partial-row gaps.

## Limits

Correlation is supported in comma-separated FROM lists. Direct view
inputs alongside correlated calls, stored view definitions containing
these functions, explicit correlated JOIN operands, WITH ORDINALITY and
multiple-array unnest remain unsupported. Existing row and memory budgets
apply. The final unmodified jsonpath.sql query still raises 0A000 on this
isolated branch because the scalar JSONPath parser lacks LIKE_REGEX
support. This slice claims no whole-file pass.
