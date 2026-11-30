# Next slice: nonexecuting INSERT preparation

This is a source-reviewed implementation plan for 007e, not completed behavior.
Scope the first branch to the existing `INSERT ... VALUES` subset, with fixed
and inferred parameter declarations. No RETURNING, DEFAULT, INSERT SELECT,
constraints, conflict handling or extra DML should be implied.

## Current boundary

engine::execute currently resolves target columns, binds and evaluates each row,
stages every result, checks final catalog payload, then extends the target table.
The final publication is already statement-atomic, but preparation and execution
are mixed. A runtime error in an early row can precede a binding error in a later
row. Prepared INSERT must bind all expressions before runtime evaluation.

Session owns catalog locking, transaction working copies, aborted state and
durable publication. Outside an explicit transaction it clones the catalog and
publishes a successful write; inside a transaction it mutates the working copy
and marks it dirty. Keep that ownership. Preparing a statement must never invoke
publish, acknowledge a commit, or mark a transaction dirty.

## Proposed internal API

1. `prepare_insert(insert_ast, &Catalog, parameter_mode) -> PreparedInsert`:
   resolve the target relation and column map first; reject unknown/duplicate
   target columns and row arity errors; bind all VALUES expressions in source
   order using one inference context; apply target-column assignment coercions;
   finalize parameter consistency. Return parameter types and NoData metadata.
2. The owned plan contains the target name, an exact schema signature of names
   and types, target indexes, bound rows and parameter declarations. It contains
   no table rows or mutable catalog reference. Do not clone an entire catalog
   merely to describe a write, and do not evaluate against sample NULL values.
3. `execute_insert(plan, &mut Catalog, &[Value]) -> Output` validates supplied
   parameters, verifies the target still has the planned schema, and computes
   current row/capacity constraints. Evaluate into staged rows, accounting for
   existing catalog payload plus each retained value incrementally. Publish the
   staged rows with one final extend only after all checks succeed. Return the
   actual `INSERT 0 n` command tag.

Unlike the SELECT plan, an INSERT plan cannot hold an immutable catalog borrow
through execution because execution needs mutable access. The initial API should
prepare and execute under the same session-owned catalog lock. Still check the
target schema before writing so an accidentally retained plan cannot address old
column indexes after a schema change. Reject changed/missing schemas explicitly
and require re-preparation. This is a scoped internal seam, not PostgreSQL cache
invalidation parity. Future session-lived statements need original syntax,
dependency tracking and reanalysis rules, not just a schema fingerprint.

Current table occupancy and total catalog bytes are execution-time constraints,
not immutable properties of preparation. A later execution must observe current
rows, never a copied preparation snapshot. Resource failures in staging must
leave every earlier row from that statement unpublished. Preserve parameter
count, per-value and aggregate bounds from 007c.

## Reference guidance

PostgreSQL 18.7 analyze.c:transformInsertStmt calls setTargetTable and
parse_target.c:checkInsertTargets before transforming VALUES. transformInsertRow
and transformAssignedExpr apply target assignment contexts, allowing unknown
parameters to acquire target types. Do not apply SELECT's final unknown-to-text
fallback to INSERT values before assignment. Multirow VALUES uses the same target
columns for every transformed row. Explicitly known parameters retain their type;
assignment coercion is separate from changing a parameter declaration.

plancache.c:CompleteCachedPlan captures analyzed queries and dependencies for
retained plans; schema changes can force revalidation. This remains a later
statement-lifetime concern. The first INSERT seam should preserve current simple
statement behavior without claiming a session cache exists.

## Utilities before extended protocol

CREATE TABLE, DROP TABLE, BEGIN, COMMIT, ROLLBACK and empty input need explicit
prepared-statement variants before general extended execution. PostgreSQL treats
ordinary utility syntax as CMD_UTILITY in transformStmt and performs important
utility validation during execution. Do not run CREATE/DROP against a throwaway
catalog during Parse merely to obtain NoData: that both conflates error phases
and risks introducing side effects. Keep syntax validation separate, return
honest NoData metadata, and execute the real command once under session ownership.

Transaction controls belong to Session, not the row executor. Parse/Describe of
BEGIN must not begin a transaction. A failed preparation during an existing
transaction must enter its failed state through the session error path. Future
implicit extended cycles must group execution through Sync; today's simple-query
auto-publication must not be reused as the final extended transaction contract.

## Acceptance tests for the branch

- Preparing/describing valid INSERT leaves rows, dirty state and durable files
  unchanged. Target/column/type errors arise without evaluating any row.
- Unknown parameters infer from assignment targets; explicit parameters retain
  their declared type and undergo supported assignment conversion separately.
- Invalid later-row binding prevents earlier-row evaluation; runtime failure in
  any staged row leaves the entire insert unpublished.
- NULLs, reordered/omitted target columns, multiple rows, command counts and
  described parameter types match independent reference probes.
- Parameter values that resemble SQL remain data. Validate even unused values.
- Repeated large parameters cannot build an oversized staging vector before its
  bound is checked; current table capacity and total catalog limits still apply.
- Changed/dropped targets fail safely; newly inserted rows after preparation are
  included in execution-time capacity checks.
- Explicit transaction commit/rollback/error recovery and crash/durability tests
  exercise the same refactored write path. No failed preparation publishes a WAL
  record. Preserve existing simple-query regression results.

Run real reference prepare/describe/execute probes before specifying exact error
messages or phases beyond this source audit. No database probe was run for this
design document.
