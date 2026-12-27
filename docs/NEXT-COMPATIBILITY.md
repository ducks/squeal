# Next whole-test compatibility candidates

Slices 021 through 026 now cover all three candidates. See the
[recorded runs](../evidence/milestones/026-upstream-profiles.json).

## Historical audit

Static audit on 2026-11-28 against the pinned PostgreSQL 18.7 source under
`.cache/postgresql-18.7/`. No candidate was executed, no external service was
changed, and no new pass is claimed. These are bounded candidates based on the
constructs in each complete file, not an exhaustive ranking of all 235 tests.

The reporting changes identified below were subsequently implemented in slice
009. See [current report semantics](COMPATIBILITY-REPORTING.md); the reporting
analysis below describes the implementation at audit time.

The current recorded baseline is one complete boolean pass plus independent SQL,
wire, transaction and recovery tests. More scalar expressions help applications,
but do not make the much broader upstream case.sql a pass.

## Three narrow candidates

| Candidate | Missing implementation | Fixture/dependency assessment |
| --- | --- | --- |
| **md5** | A real MD5 implementation with text and bytea overloads; bytea type/input/output and wire metadata; normal function binding, NULL handling and invalid-type diagnostics. | src/test/regress/sql/md5.sql consists entirely of 14 scalar SELECTs over literal strings. No table, C module, sequence or prior statement result is referenced. Strongest candidate for a separately audited standalone profile. |
| **oid** | OID input/output with unsigned width and PostgreSQL's accepted signed inputs; OID/integer equality resolution; oidvector validation; non-throwing input-error API beyond boolean; aliases without AS. Persisted type/value validation must recognize the new type. | src/test/regress/sql/oid.sql creates, fills and drops its own OID_TBL. No external table is referenced. It also explicitly exercises oidvector, so implementing just oid is insufficient. |
| **lseg** | Actual point and line-segment values; float literal parsing, including exponents; point/lseg constructors; accepted geometric input forms, NaN, canonical output and exact errors; non-throwing type-input API. Persisted values and wire types must be real. | src/test/regress/sql/lseg.sql creates and fills its own LSEG_TBL, then checks malformed input. Its point() calls are built-ins, not references to a point-table fixture. It leaves its table for later tests, so a standalone run needs an isolated database. |

For md5, preserve upstream expected-output alternatives md5.out, md5_1.out and
md5_2.out. The source explicitly discusses OpenSSL FIPS behavior. Do not choose
an error-only variant or invent a crypto policy merely to obtain a pass. A
successful implementation must hash arbitrary input bytes, including independent
non-fixture tests, not recognize the RFC vectors. Bytea needs its actual binary
semantics and proper input validation, not a text alias.

For oid, sources to inspect before implementation include
src/backend/utils/adt/oid.c and src/backend/utils/adt/numutils.c. Unsigned OID
comparisons, compatibility casts, accepted negative input, overflow, trailing
garbage and vector errors must be checked against the reference. pg_input_error_info
is part of the test, including SQLSTATE and message fields.

For lseg, src/backend/utils/adt/geo_ops.c and float.c supply the primary behavior.
Implementing only the shapes appearing in this file would be a shortcut. This
candidate also introduces geometric types that are less directly useful to the
Discourse demo than numeric operations, joins, catalog queries or bytea.

Recommended order by narrow whole-test scope is md5, oid, then lseg. Recommended
product priority may differ: numeric behavior, joins and catalogs remain useful
foundations even when their corresponding upstream files are farther away.

The three files are currently assigned conservative prerequisites by the runner:
all prior stages of src/test/regress/parallel_schedule. The static observations
above are not yet a replacement for that recorded dependency closure. Before a
new standalone profile is scored, run its complete unchanged file against a
fresh reference database and prove that no prior setup is required. Retain the
original SQL, expected files, tool pin and hashes. Then run the same whole file
against an empty Squeal database with the same prerequisites.

## Short files that are not small implementation slices

- varchar.sql and char.sql create TEMP tables that hide permanent tables from
  test_setup.sql. After DROP, they use the permanent fixtures again. They require
  correct temporary-table scope/name resolution and type modifiers. char.sql also
  tests the distinct quoted one-byte "char" type. Removing the later queries or
  replacing the fixtures would not be an unchanged whole-test pass.
- int2.sql and int4.sql rely on test_setup fixtures and cover arithmetic, overflow,
  non-decimal/underscored inputs, float/numeric rounding and VALUES relations.
  int2 also tests int2vector; int4 includes to_char, gcd and lcm. Existing integer
  SELECT support does not put either complete file one small patch away.
- delete.sql is only 25 lines, but begins with SERIAL PRIMARY KEY and uses repeat,
  char_length, DELETE aliases and invalid original-name references. Sequences,
  defaults and uniqueness cannot be accepted as no-ops to get through setup.
- case.sql includes floating-point values, CASE, NULLIF, arithmetic, UPDATE,
  subqueries, functions, domains, arrays and user-defined operators. Adding
  NULLIF/GREATEST/LEAST does not complete those dependencies.

## Running the full schedule as a diagnostic

The current CLI already accepts:

```sh
nix-shell --run 'cargo run -- run --engine squeal --server target/debug/squeal --profile core --timeout-secs 120'
```

This command was inspected, not executed by this audit. src/main.rs creates a
unique evidence/runs directory, an owned Squeal data directory and a loopback
listener, and passes the original parallel schedule to pg_regress with
--use-existing. src/process.rs clears ambient libpq settings, owns child process
groups and kills descendants on timeout. It does not target an existing database.
The 120-second bound applies to the pg_regress subprocess, not the archive
verification or the total command runtime. An early timeout is not a test result
for the remaining files.

These are useful process-isolation measures, not a complete filesystem sandbox.
Upstream psql tests include client file output and shell-related commands. Most
inspected output paths use PG_ABS_BUILDDIR, but this audit did not prove every
scheduled client command stays under that directory. Run a full diagnostic in an
isolated working directory with bounded disk/resources, and retain logs for
timeout or server death. Do not remove the timeout simply to force completion.

The audit identified these reporting gaps, subsequently addressed by slice 009:

1. The current core profile uses origin unchanged_upstream. Only transactions-probe
   has the explicit missing-prerequisite diagnostic origin. Add an explicit core
   diagnostic mode or equivalent report classification before publishing its
   outcomes as dependency-qualified coverage.
2. apply_results currently copies TAP passed/failed statuses and clears blockers
   for any raw pass with unchanged_upstream origin. It does not check that the
   test's prerequisite closure succeeded. Preserve raw output matches separately
   from compatibility eligibility when setup failed.
3. Missing test_setup/C-module/fixture objects should be recorded as dependency
   blockers, distinct from the tested SQL construct failing. Retain the exact
   diffs; classify the cause without rewriting the expected output.
4. The current summary counts squeal_upstream_passes only if the entire selected
   run succeeds. A mostly failing core run therefore reports zero exact passes
   even if boolean still matches. Keep the previously recorded standalone pass
   separate from that run's raw results.
5. On run failure, selected files without TAP output become blocked. Distinguish
   not reached, timeout, server crash, unsupported behavior and missing fixtures
   when interpreting the report. Keep the full 235-test denominator.

The audit itself did not implement those changes or execute a full suite.
See STATUS.md for subsequent implementation and diagnostic results.
