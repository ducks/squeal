# Rejecting transaction preparation

Squeal does not store prepared transactions. In an explicit transaction
PREPARE TRANSACTION ends the block, discards changes and reports 55000.
A transaction that has executed session-local table commands reports
0A000 instead. An already failed block rolls back. The marker belongs
to the transaction, independent of whether a temporary table created
in a previous transaction remains in the session.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/prepare_temp.py
make lint
```

PostgreSQL 18.7 matched 82 observations on each WAL layout, including
a read, write, drop, creation and rollback of changes to a permanent
table. The tests compare rows, SQLSTATE, message and detail. They do
not establish support for two-phase commit, prepared transaction
recovery, or the full prepared_xacts file.
Lint passed.
