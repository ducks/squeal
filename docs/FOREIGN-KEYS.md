# Integer foreign keys

Slice 011b112 implements named, immediate, single-column constraints on
smallint, integer and bigint columns. The parent must have a primary key
or an unconditional unique index on that column. Partial and expression
indexes cannot establish the required uniqueness.

```sql
ALTER TABLE ONLY public.child
    ADD CONSTRAINT child_fk FOREIGN KEY (parent_id)
    REFERENCES public.parent(id) ON DELETE CASCADE;
```

The engine records parent table and supporting index OIDs, both column
positions and the declared delete action. It validates existing rows
before publishing the ALTER. DROP CONSTRAINT releases the dependency.
Dropping a referenced table, primary key or index fails with 2BP01 while
the dependency remains. Dropping the child also releases the dependency.

INSERT and COPY check retained rows after BEFORE triggers and before
publication. NULL child values bypass the lookup. Integer comparisons use
the full signed 64-bit value. A self-reference can point to a later row
of the same statement. An orphan aborts the statement with SQLSTATE 23503
and the constraint name in the wire error. Prepared statements check
current constraints at execution.

Recovery validates metadata on individual WAL deltas, then validates
references against complete rows after reconstruction. The predecessor
can contain parent rows absent from an append record. Snapshot recovery
also checks complete references.

## Scope

The [reference contract](FOREIGN-KEY-CONTRACT.md) inventories 16 default
NO ACTION, 13 CASCADE and three SET NULL declarations. Squeal persists
these choices. [Row changes](ROW-MUTATIONS.md) enforce NO ACTION and reject
deletes requiring CASCADE or SET NULL with 0A000. Unnamed, composite,
deferred and non-integer keys remain unsupported. Each table can have up
to 128 foreign keys.

## Verification

Run in the project Nix shell with the pinned PostgreSQL 18.7 installation.

```sh
make lint test test-foreign-keys test-routines
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-foreign-keys-011b112/strict --timeout 1800 --restart-query "SELECT user_id, profile_background_upload_id FROM public.user_profiles ORDER BY user_id"
```

The live suite matched 76 PostgreSQL observations in each of four
configurations covering append and preallocated WAL with checkpoints every
1 or 1000 commits. It includes failed ADD on existing orphans, mixed widths,
forward self-references, prepared writes, fragmented COPY, dependency drops,
rollback and restart. Recovery rejected 13 checksummed mutations in each
configuration and accepted all four valid controls.

## Unchanged restore

The [release replay](../evidence/milestones/011b112-foreign-keys.json)
finished with psql exit 0, empty stderr and no timeout. The server returned
32 ALTER TABLE tags after the fifth trigger. All 401 COPY counts matched
the input in dump order, totaling 6,302 rows. A query for user IDs and
profile background upload IDs returned the same three rows after killing
and restarting the server on the same store.

This verifies successful execution of the unchanged dump and a restart
probe. The separate [PostgreSQL round trip](DISCOURSE-RESTORE.md) compares
a fresh pg_dump with the original. Application boot and broader read
compatibility remain open. The upstream regression schedule was not rerun.

Lint passed with 405 Rust tests passing, six ignored, 22 Python tests and
203 storage tests across 22 suites. The SQL suite matched 2,074 statements.
Known differences remain in constant cast and varchar assignment error
timing and folded COALESCE metadata.
