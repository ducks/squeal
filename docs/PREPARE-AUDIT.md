# Nonexecuting SELECT preparation audit

Audited against the pinned PostgreSQL 18.7 source. This is a source review and
review of the internal Squeal refactor, not measured PostgreSQL phase-parity
evidence. An attempted disposable Ruby pg reference probe did not complete:
the initial Nix invocation was denied by the sandbox and the escalated retry was
aborted before returning a process/session identifier. No successful reference
prepare/describe result is claimed here.

## PostgreSQL phase boundaries

In src/backend/tcop/postgres.c, exec_parse_message performs parse analysis and
rewrite through pg_analyze_and_rewrite_varparams, then completes a CachedPlanSource.
It does not execute the SELECT or a write. Parameter types and the result
descriptor become properties of the analyzed statement. SQL PREPARE follows
the same analysis/cache path in src/backend/commands/prepare.c:PrepareQuery.

exec_describe_statement_message emits ParameterDescription and either
RowDescription or NoData. For returning statements it calls
CachedPlanGetTargetList. In src/backend/utils/cache/plancache.c, that function
revalidates the analyzed query and returns its target list without running the
executor. PlanCacheComputeResultDesc derives output metadata from analyzed target
expressions. Description is therefore not a zero-row execution of the query.

Parse analysis can still fail: missing relations/columns, invalid operators,
incompatible types, and invalid input conversion for an unknown literal are not
deferred merely because no rows are executed. An unknown literal cast such as
`'bad'::boolean` is distinct from an expression requiring runtime evaluation,
such as a text column cast to boolean. PostgreSQL may additionally fold constants
during later planning. Do not infer general planning-error timing parity from
the new Squeal seam.

## Squeal refactor review

The reviewed prepare_select binds source structure, predicates, projections,
ordering and pagination expressions. It does not call source_rows, page_count
or bind::evaluate. Its describe method copies bound column metadata only.
PreparedSelect::execute owns all existing row production, runtime pagination
validation, filtering, evaluation, DISTINCT, ordering and result limits. Normal
SELECT dispatch now passes through this same preparation path, avoiding a second
implementation solely for metadata.

SourcePlan borrows immutable table row slices from the catalog. The resulting
PreparedSelect lifetime is tied to that catalog borrow, so Rust prevents a
catalog mutation while the plan remains live. This is an honest scoped binding
interface, not a session-lived prepared statement cache or a snapshot/versioning
implementation. Future retained statements must rebind/revalidate against schema
changes and execute against appropriate current transaction state. They must not
silently retain copied rows from preparation.

The current seam is SELECT-only and does not add SQL PREPARE, parameter syntax,
wire Parse/Describe, implicit extended transactions or named statement lifetime.
In particular, exposing metadata internally does not make Ruby exec_params work.

## Follow-up reference probes

Run these with real pg prepare, describe_prepared and exec_prepared calls against
a fresh reference database, recording the stage of each error rather than only
the final result:

- A row-dependent failing text-to-boolean cast: description should not read rows.
- Negative LIMIT/OFFSET: binding versus runtime count validation.
- Missing names in an unreachable CASE branch and under LIMIT 0: still bind errors.
- An empty source with typed projections: description must preserve names/OIDs.
- The supported table function with invalid runtime arguments: description must
  not call the function to discover its shape.
- Insert rows after preparation, then execute: future retained statements must
  not freeze the original table contents.
- Change a prepared query's result shape through schema changes: inspect cache
  revalidation and fixed-result errors before designing long-lived plans.

These are proposed probes, not recorded passing results. The current internal
refactor is validated by its Rust phase-boundary tests and existing SQL/client
regressions; that evidence should remain separate from future wire phase parity.
