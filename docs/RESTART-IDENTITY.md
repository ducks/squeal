# Restarting owned sequences

`TRUNCATE … RESTART IDENTITY` resets owned sequences to their configured starts.
Ownership includes serial and identity columns and explicit `OWNED BY` links.
A default referencing an unowned sequence leaves that sequence alone.
Identity declarations accept sequence options such as `START WITH` and
`INCREMENT BY`. LIKE INCLUDING IDENTITY copies the definition into a new sequence.

A restart creates a new local version for each affected sequence. Calls advance
that version until commit. Rolling back to an earlier version restores its state,
while rolling back to a savepoint in the same version retains consumed values.
Session currval remains available after rollback.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/restart_identity.py; make lint'
```

Lint passed and all 59 observations matched PostgreSQL. This differential probe covers PostgreSQL 18.7 truncate.sql lines 183–235,
additional savepoint and LIKE behavior, and independent sequence consumption.
It provides no full upstream test credit. CASCADE and ONLY are outside this
slice. This check does not establish concurrent isolation or crash recovery.
