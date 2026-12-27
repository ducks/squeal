# Durable row triggers

Slice 011b111 attaches BEFORE row triggers to public tables. The supported
declaration has one UPDATE OF column, a WHEN expression and a zero-argument
[trigger function](TRIGGER-FUNCTIONS.md).

```sql
CREATE TRIGGER filter_visit BEFORE INSERT OR UPDATE OF source ON visits
  FOR EACH ROW WHEN (new.source = ANY (ARRAY[1, 2]))
  EXECUTE FUNCTION hooks.filter_visit();
```

The engine checks both column references and resolves the function by OID.
WHEN supports IS NOT NULL on a NEW field or integer equality against an
array of 1 to 128 int4 literals. The latter accepts smallint, integer and
bigint columns. NULL never satisfies either predicate.

INSERT and COPY evaluate defaults before firing triggers in name order.
RETURN NULL skips the row before NOT NULL, CHECK and index enforcement.
Only retained rows count toward the command tag. A raised exception
discards the statement's staged rows. Prepared inserts read the current
attachments at execution. Function replacement keeps the same OID, and
DROP FUNCTION fails with 2BP01 until dependent triggers are removed.

Tables store up to 128 triggers in the catalog. Recovery checks ordering,
unique names, function identities, referenced columns and predicate types
without firing on existing rows. Older tables default to no triggers.

[UPDATE](UPDATE.md) fires a trigger only when the SET list names its
UPDATE OF column and WHEN matches the proposed row. Queries on pg_trigger,
other event combinations, arbitrary WHEN expressions and trigger functions
that rewrite rows remain outside this slice. See the
[PostgreSQL reference contract](TRIGGER-ATTACHMENT-CONTRACT.md).

## Verification

Run from the repository root inside the project Nix shell.

```sh
make lint test test-routines
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-trigger-attachments-011b111/strict --timeout 1800
```

The live test matched 56 PostgreSQL 18.7 observations for each combination
of append or preallocated WAL and checkpoint intervals 1 or 1000. It
compares command tags, query rows, SQLSTATE and guard exception messages
across process restarts. The Rust recovery test rejects eight malformed
attachment cases.

## Unchanged dump

After 904 explicit indexes the release build attached all five original
triggers. The next statement starts on line 38379. On line 38380 psql
reported 42601 for the [foreign key](FOREIGN-KEY-CONTRACT.md) from
`user_profiles.profile_background_upload_id` to `uploads.id`. It exited
with code 3 without timing out. The [milestone record](../evidence/milestones/011b111-trigger-attachments.json)
includes both hashes. Full restore remains open and no upstream pass is claimed.

Lint passed along with 403 Rust tests, 22 Python tests and 202 storage tests
across 21 suites. Six Rust tests were ignored. The SQL suite matched 2,074
statements. Constant cast and varchar assignment error timing and folded
COALESCE metadata still differ.
