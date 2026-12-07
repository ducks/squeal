# Post-creation column defaults

Slice 011b21 adds `ALTER TABLE [ONLY] name ALTER [COLUMN] column SET DEFAULT
expression` and `DROP DEFAULT`. This supports the post-creation default stage of
logical import. It does not complete a Discourse schema restore or application boot.

The expression boundary is the same as CREATE TABLE defaults: supported literals,
casts and unary signs, and supported nextval calls bound to actual sequence
identities. SET changes future omitted/DEFAULT values without rewriting stored
rows. Explicit NULL still bypasses the default. DROP removes the default and is
idempotent when no default exists; it does not remove NOT NULL constraints.
ONLY has its ordinary meaning for supported standalone tables; inheritance and
partitioning are not implemented.

Binding, type checking and aggregate memory accounting finish before metadata is
changed. A failed replacement leaves the previous default and dependencies intact.
No nextval value is allocated by SET, Parse, Bind or Describe. An INSERT evaluates
the installed default at execution. Replacing/dropping a default releases its old
sequence dependency; other columns' dependencies continue to block DROP SEQUENCE.
These metadata changes participate in commit/rollback, WAL and checkpoints.
Already consumed sequence values retain their independent rollback behavior.

Prepared ALTER utilities defer execution normally. Existing prepared INSERT plans
reject changed default metadata with 0A000 and must be prepared again; automatic
PostgreSQL-style replanning remains unfinished. The ActiveRecord qualification
prepares inserts after installing defaults and does not claim that limitation is
resolved. Other ALTER actions, multiple actions, inheritance, identity/serial,
regclass casts, ownership, and general volatile expressions remain separate work.

## Qualification

`tests/alter_default_cases.py` compares values, command tags, protocol metadata and
expected failures against the pinned PostgreSQL 18.7. It covers replacement/removal,
array and JSONB defaults, deferred varchar errors, NOT NULL behavior, transactions,
sequence allocation/dependencies and prepared utility execution. Dependency error
messages remain engine-specific; those two checks compare SQLSTATE only.

`tests/storage.py` kills and restarts the server with both WAL and checkpoint
recovery, verifying committed alterations, loss of uncommitted alterations, and
persisted dependency removal. Unit checks cover nonexecuting preparation, stale
prepared inserts, metadata atomicity and rejection of unsupported ALTER forms.
The unchanged Ruby pg/ActiveRecord adapter installs defaults, writes generated IDs
30 and 31, removes a default, and observes the expected label and SQL NULL.

Commands and final counts are recorded in
[the milestone evidence](../evidence/milestones/011b21-alter-defaults.json).

## Separate finding

The first differential probe found an existing metadata mismatch for
`COALESCE(varchar(2)_column, NULL)`: PostgreSQL retains typmod 6 while Squeal reports
-1. Values matched. The default probe now explicitly casts the column to text;
the varchar typmod discrepancy is unresolved and receives no compatibility credit.
The original diagnostic is retained with this slice's raw evidence.
