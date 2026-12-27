# Single-table row changes

[UPDATE](UPDATE.md) and [DELETE](DELETE.md) accept WHERE expressions and
RETURNING lists of unqualified columns over both query protocols.
UPDATE also accepts a joined FROM source, aliases and qualified
RETURNING columns. Named
statements infer parameter types across SET and WHERE. The executor checks
target identity and column types again at execution.

The engine scans the table under the existing serialized transaction model.
Each UPDATE reads the original row, fires matching BEFORE UPDATE OF triggers
and checks immediate uniqueness before proceeding to the next row. A skipped
row keeps its old values and contributes nothing to RETURNING or the count.
DELETE projects old values. Foreign keys are checked against the proposed
rows, including self-references. Required CASCADE and SET NULL actions
currently fail with 0A000.

The executor stages the full replacement table, rebuilds ordered, GIN and
BRIN indexes and validates the candidate catalog before publishing it.
A late error discards all staged rows and results. The existing WAL
replacement record carries the new rows. Even a one-row edit can cost a
full scan, index rebuild and table rewrite. No concurrency or throughput
improvement is claimed.

## Verification

Run in the project Nix shell with the pinned reference installed.

```sh
make lint test
make test-row-mutations
make test-wire test-extended-wire test-named-wire test-foreign-keys test-transactions test-storage
```

The focused suites matched 80 UPDATE and 62 DELETE observations against
PostgreSQL 18.7 on each WAL layout. The combined named statement test
checked rollback, failed transactions, committed writes, key reuse and
restart after each command on append and preallocated WAL, with checkpoint
intervals of 1 and 1000. The fixture includes a partial covering btree, an
integer array GIN index and a timestamp BRIN index.

### Restored Discourse data

```sh
python3 tests/discourse_mutations.py evidence/runs/20261226-boot/store
```

Pass a stopped synthetic restore. The test copies the store to a temporary
directory. On topic 10 it changed the raw text of post 12 and removed
post 13, checked rollback against the original rows, committed the same
two SQL statements and verified the result after killing and reopening
the server. This test exercises storage directly. Rails callbacks,
cooked HTML updates, counters and authenticated editing remain untested.

The integration run passed lint, 423 Rust tests (six ignored), 24 Python
unit tests, 56 wire tests, seven transaction tests and 203 storage tests.
The existing foreign key suite also passed 76 comparisons and four restart
cases.
