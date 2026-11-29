# Standalone comments compatibility audit

The first full-core diagnostic matched the unchanged comments test, but did not
credit it because its conservative prerequisite closure included 40 earlier tests.
This audit discharges that closure using the complete pinned file and fresh
reference and Squeal databases. It does not change the SQL engine or fixtures.

## Dependency review

PostgreSQL 18.7 src/test/regress/sql/comments.sql contains six literal SELECTs
with explicit aliases. It exercises trailing, embedded, multiline and nested
SQL comments, including quotes and SQL-like text inside comments. There are no
FROM clauses, fixture tables, DDL, functions, extensions, C modules, variables,
filesystem operations or results from earlier statements. Its expected output is
src/test/regress/expected/comments.out.

The runner's comments profile executes that whole original file through pinned
pg_regress and psql. Each invocation owns a newly initialized database and data
directory. It does not run test_setup or inject fixture rows. Existing archive
and tool checks still verify the full regression fixture tree before execution.

Reference and Squeal negative controls append a mismatch marker only to a
disposable expected-output copy. They must fail and receive zero compatibility
credit. The original expected file remains unchanged and hash-verified.

## Scope

This is an upstream client/server pipeline pass. psql interprets comments while
processing the script, so this file alone does not establish the server parser's
complete comment/lexer correctness. Existing independent SQL tests exercise
server-side comments separately. No general SQL, storage, concurrency or security
claim follows from this additional pass.

The new standalone dependency exception applies only to comments and boolean.
Other files retain their conservative prerequisite closures. Earlier diagnostic
reports retain their original classifications; they are never rewritten to
inflate a past run's score.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-reference'
```

The reference-runner suite includes fresh reference and Squeal positive/negative
comments runs, the existing boolean profiles, tampered-fixture rejection, invalid
pins, startup failures, timeouts, server crash and signal cleanup. Clean-revision
reports and source/output hashes are retained in
[evidence/milestones/010-comments.json](../evidence/milestones/010-comments.json).
All three reports identify clean implementation revision `52b8c63`. Fresh
reference and Squeal comments runs passed. The full diagnostic completed all
235 results in 11.789 seconds: two qualified passes, one independent failure and
232 blocked results. Its normal mismatch exit was 1. Historical reports are unchanged.

The validation command exited 0: 15 Rust tests, six bootstrap tests, all 14 real
reference-runner scenarios, formatting and Clippy passed. Both engines matched
the complete comments output and rejected the negative control. No server source
or upstream fixture was changed by this slice.
