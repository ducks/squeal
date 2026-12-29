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

## Slice 392 · Demand for correlated calls

With two comma-separated sources, the executor now visits each result of
a correlated `unnest` or `pg_input_error_info` as the consumer requests it.
The executor still builds the outer input and one function result at a
time. It stops before invoking the function on the next outer row when
the consumer has enough matches.

```sql
SELECT x, e.message
FROM unnest(ARRAY['integer','nosuchtype']) x,
     LATERAL pg_input_error_info('1',x) e
LIMIT 1;
```

Both servers return one row containing `integer` and NULL. Requiring the
second row with `OFFSET 1 LIMIT 1` raises 42704. A simple comparison
between an outer integer or text column and a same-type literal can
exclude outer rows before the function runs. The consumer rechecks the
comparison. Other filters retain their normal evaluation point, so more
complex outer conditions can still expose errors on excluded rows.
Three or more sources still use eager expansion. Candidate and byte
limits apply to the rows visited.

The reference came from the shared `.cache` and the build used an
existing Cargo target. In a fresh checkout, build in the default target
and omit the copy.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && CARGO_TARGET_DIR=/tmp/squeal-382/target cargo build --bin squeal && cp /tmp/squeal-382/target/debug/squeal target/debug/ && python3 tests/lateral_input_info.py && python3 tests/lateral_values.py && python3 tests/view_join_volatile.py && make check && git diff --check'
```

All 33 array and diagnostic checks and 20 lateral VALUES checks matched
PostgreSQL 18.7. Squeal also passed the limit checks. The 12 new cases
cover skipped and required errors, both sides of a filter, ordering,
offsets and aggregation. The volatile view suite matched nine row checks,
eight SQLSTATEs, 20 reuse checks and 12 prepared executions. No
whole-script compatibility credit is claimed.

The guard refactor uses pattern matching supported on Rust 1.86. The schema
and temporary table guards preserve the public-heap checks. In the Nix shell,
the following passed 33 table-function comparisons, schema shadowing checks
and 70 rename comparisons in each WAL layout.

```sh
cargo build --bin squeal && python3 tests/lateral_input_info.py && python3 tests/scoped_alter_target.py && python3 tests/relation_rename.py
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous make lint'
```

The current Nix shell's Rust 1.99 `make lint` still fails. The diagnostic
multiset grouped by source path and message matches the earlier baseline
of 202 Clippy and compiler errors for the test target. Warnings remain enabled.
