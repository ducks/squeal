# Write preparation reference audit

Recorded for `squeal007e` against pinned PostgreSQL 18.7. The 32 cases in
`evidence/runs/007e-write-reference.json` use Ruby pg 1.7.0 and libpq 18.6,
calling `prepare`, `describe_prepared`, and `exec_prepared` separately. These
are reference observations, not 32 Squeal compatibility passes.

Reproduce from the repository:

```sh
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/write_reference.py > evidence/runs/007e-write-reference.json'
```

The Python launcher creates a fresh temporary cluster using the pinned binary,
binds only loopback, and stops the child before removing its directory. It does
not connect to an application database. The Ruby probe creates its own tables.
The report records SQL, declared and described parameter OIDs, error phase,
SQLSTATE, messages, result fields, and rows before and after execution.

## INSERT assignment contexts

The target table has `(n int, big bigint, flag bool, label text)`.

| Input or operation | Observed result |
| --- | --- |
| Four inferred target parameters | OIDs 23, 20, 16, 25; no result fields |
| Four fixed target parameters | Same OIDs and result |
| Typed text to integer or boolean | Prepare fails 42804 |
| Typed boolean to integer, integer to boolean | Prepare fails 42804 |
| Integer width conversion in either direction | Accepted; declared parameter OID retained |
| Int8 value 2147483648 assigned to int4 | Prepare succeeds; execution fails 22003 |
| Integer or boolean assigned to text | Accepted; stored strings `42` and `true` |
| Unknown literals `'1', '2', 'yes', 'label'` | Converted to target types |
| Unknown literal `'invalid'` assigned to integer | Prepare fails 22P02 |
| `'invalid'::text::int` | Prepare succeeds; execution fails 22P02 |
| Explicit reordered `(label,n)` target columns | Inferred OIDs 25, 23; values stored in mapped columns |
| One value with implicit target columns | Accepted; remaining columns default to NULL in this schema |
| Fewer values than explicit target columns | Prepare fails 42601, more target columns than expressions |
| More values than target columns | Prepare fails 42601, more expressions than target columns |
| Unequal lengths across VALUES rows | Prepare fails 42601 |
| Duplicate target column | Prepare fails 42701 |
| Missing target column | Prepare fails 42703 |
| Two rows with separate inferred integer parameters | Both OIDs 23; command `INSERT 0 2` |
| `(n,label) VALUES ($1,$1)` with inferred parameter | Prepare fails 42P08, integer versus text |

Assignment is distinct from explicit cast permission. In particular, accepting
an explicit boolean/integer cast does not justify accepting that assignment.
Likewise, unknown literals are not typed text expressions. Their type input
functions run during analysis; an explicit text-to-integer conversion can remain
an expression until execution.

All successful preparations left the target table empty. A later unresolved
column in a second row raised 42703 during preparation even when the first row
contained an expression that would fail at execution. A bad second row at
execution left zero inserted rows, both for an explicit constant cast and a
typed text parameter cast to integer.

## Utility statements through the protocol

CREATE TABLE, DROP TABLE, BEGIN, and ROLLBACK all prepared successfully with no
result fields. Preparation changed neither table existence nor transaction
status. Existing-table CREATE and missing-table DROP also prepared successfully;
execution raised 42P07 and 42P01 respectively. Successful execution created or
removed the table. BEGIN changed transaction status from idle (0) to in
transaction (2) only when executed; ROLLBACK reversed that change.

This is protocol preparation, not the SQL PREPARE statement's restricted SQL
grammar. `exec_prepared` combines Bind and Execute; its reported error phase
does not separately identify those wire messages. This audit therefore supports
the prepare-versus-execute boundary, not a finer Bind/Execute claim.

## Pinned source basis and implementation boundary

Paths below are under `.cache/reference/postgresql-18.7/`:

- `src/backend/parser/analyze.c`: `transformInsertStmt` resolves the relation
  and target columns. Each VALUES row first undergoes expression transformation,
  then assignment transformation. `transformInsertRow` permits short implicit
  rows but rejects short explicit target lists. Transforming a whole row before
  assignment explains the repeated unknown parameter conflict above.
- `src/backend/parser/parse_target.c`: `transformAssignedExpr` requests
  `COERCION_ASSIGNMENT`, returning 42804 when the coercion cannot be built.
- `src/backend/parser/parse_coerce.c`: `find_coercion_pathway` respects cast
  contexts, with an assignment fallback to I/O conversion for string targets.
  Unknown constants instead use the destination input function during analysis.
- `src/include/catalog/pg_cast.dat`: integer narrowing permits assignment;
  bool/int conversions require explicit casts. Boolean-to-text has its own
  `text(bool)` cast, explaining `true` instead of the wire-format `t`.
- `src/backend/parser/analyze.c`: general utility statements are wrapped in
  `CMD_UTILITY`; their full validation is postponed until execution.

The bounded Squeal API should prepare INSERT against an immutable catalog,
own its bound expressions and target mapping, infer parameters in assignment
contexts, and finish binding before evaluating any row. Execution checks current
schema and capacity under session ownership, stages all rows, then publishes
once. Catalog borrowing must end before mutation. Preparation must not clone a
write transaction, append rows, publish a catalog, or touch the WAL.

Prepared utility descriptions carry syntax and NoData, while execution retains
DDL validation and transaction effects. A schema signature barrier is a scoped
stale-plan safeguard, not PostgreSQL dependency invalidation or plan-cache
parity. Wire Parse/Bind/Execute lifetimes and session transaction routing remain
separate work. This probe does not establish constraint, default-expression,
RETURNING, INSERT SELECT, triggers, concurrency, or cache-invalidation behavior.
