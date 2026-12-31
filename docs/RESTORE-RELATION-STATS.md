# Restoring relation statistics

A standalone simple-query SELECT can set estimates on an existing table or
index. Values survive commit and restart. A partial update keeps omitted
fields. Clearing resets pages and visibility counts to zero and tuples to -1.

```sql
CREATE TABLE measurements (id integer);
SELECT pg_restore_relation_stats(
    'schemaname', 'public', 'relname', 'measurements',
    'relpages', 7, 'reltuples', 41.5::real
);
SELECT relpages, reltuples, relallvisible, relallfrozen
FROM pg_class WHERE oid = 'measurements'::regclass;
SELECT pg_clear_relation_stats(relname => 'measurements', schemaname => 'public');
```

[Argument validation](RELSTATS-ARGS.md) reports warnings and returns false
when a pair is invalid but still applies valid pairs. Invalid required names
fail the statement. The [catalog](RELATION-ESTIMATES.md) stores estimates
by relation identity. Session-local targets use pg_temp and never enter the
persistent catalog. The [transaction lock set](RELSTATS-LOCKS.md) reports
ShareUpdateExclusiveLock on the table and, where applicable, its index.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/restore_relation_stats.py && python3 tests/relstats_locks.py'
TMPDIR=/tmp nix-shell --run 'make lint && RUST_MIN_STACK=8388608 make test'
TMPDIR=/tmp nix-shell --run 'make test-sql && make test-storage'
TMPDIR=/tmp nix-shell --run 'cargo build --release --locked --bin squeal --bin squeal-regress'
TMPDIR=/tmp nix-shell --run 'target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600'
```

The [release evidence](../evidence/milestones/613-restore-relation-stats.json)
includes the isolated pg_regress driver, validation commands and artifact hashes.
All 46 comparisons per WAL layout and 48 lock checks matched PostgreSQL 18.7.
The focused comparison covers successful response metadata, rows, warnings,
errors, rollback, savepoints and both WAL layouts across server restart.
On failed calls PostgreSQL can send a row description before the error.
Squeal sends the error directly. The test compares diagnostics for these calls.

## Limits

Only standalone calls with literal arguments and casts are supported.
The permission check covers owners and the default administrator.
Delegated MAINTAIN privileges and arbitrary SQL expressions are outside
this slice. Page counts are estimates. Imported estimates do not change
physical storage, freeze tuples or replace planner column samples.
Lock visibility uses Squeal's serialized transactions.

The upstream stats_import file still fails. The partition child storage
option and schema-qualified sequence fail during setup. Attribute statistics
import and the corresponding catalog queries remain unsupported.
