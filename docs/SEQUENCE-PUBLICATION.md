# Sequence defaults in multirow inserts

The transaction owns the database lock during INSERT. Each default advances
its sequence in evaluation order. The server records the last state of each
existing sequence and publishes these states in a separate durable commit
before returning the result or reporting a statement error. A rolled-back
INSERT still consumes sequence values. New sequences in an open transaction
remain provisional. Direct nextval and setval retain immediate publication.

A crash during an unfinished statement can lose allocations before publication.
No results are sent during that interval. A storage failure takes precedence
over an INSERT error and makes the database unavailable until restart.

Run `python3 tests/sequence_publication.py` after building the server. Fifteen
checks matched PostgreSQL on each WAL layout, followed by forced restart checks
of both serial sequences and row visibility. The fixture includes 4,000 rows,
a rollback, a duplicate key in a later row and a provisional sequence.
Also run `python3 tests/sql_differential.py --sequence-defaults-only`
and `make lint test`.
