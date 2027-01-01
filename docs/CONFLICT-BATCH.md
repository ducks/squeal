# Multi-row INSERT ON CONFLICT

Slice 646 supports ordinary column conflict targets for DO NOTHING and
multi-row VALUES and SELECT input for DO NOTHING and DO UPDATE. Inference
uses the primary key or a matching non-partial simple unique index.
Targeted DO NOTHING still raises a uniqueness error on an unrelated key.

Each input runs against a private catalog containing the effects of prior
inputs. An ignored row cannot reserve keys in other indexes. Updates keep
their row slots and inserts append, so a second attempt to update an
affected slot raises SQLSTATE 21000 even after a key change. A WHERE
condition that rejects an update leaves the slot available. A failed
statement discards the candidate, while sequence draws stay consumed.

## Verification

Run in the project Nix shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/conflict_batch.py
python3 tests/login_queries.py
make lint
```

All 35 batch observations and 100 login SQL observations matched PostgreSQL
18.7. The batch checks cover mixed inserts and updates, RETURNING, multiple
unique indexes, errors and hints, rollback, sequence consumption, SELECT
input and restart. The native 257-row rejection left the table unchanged.
Lint passed.

## Limits

Each row can rebuild the target indexes. Batches are limited to 256 inputs
and the product of input count and initial table size cannot exceed 100,000.
The executor checks the statement timeout between inputs. Multi-row
conflict handling rejects partitioned targets and tables with triggers.
Expression and partial index inference, explicit collations, operator
classes and ON CONSTRAINT are outside this slice. The complete upstream
insert_conflict file still fails.
